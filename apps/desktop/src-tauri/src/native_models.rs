use crate::{AppState, hardware};
use rust_rag_model_management::{
    CpuBackend, CustomSource, ModelError, ModelManager, ModelOptions, NativeModel,
    NativeModelLibrary, NetworkPermission, RecommendationHardware,
};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, State};

fn code(error: ModelError) -> String {
    error.code().into()
}

impl AppState {
    pub(crate) fn models(&self) -> Result<&ModelManager, String> {
        self.model_manager
            .get_or_init(|| {
                let mut options = ModelOptions::new(self.data_dir.join("models"));
                options.network_permission = NetworkPermission::CustomHttps;
                ModelManager::open(&self.data_dir, options)
            })
            .as_ref()
            .map_err(|error| error.code().into())
    }
}

async fn blocking<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, ModelError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|_| "storageError".to_owned())?
        .map_err(code)
}

#[tauri::command]
pub async fn native_models(state: State<'_, AppState>) -> Result<NativeModelLibrary, String> {
    let manager = state.models()?.clone();
    let settings = state.settings.lock().map_err(|_| "busy")?.clone();
    blocking(move || {
        let mut system = sysinfo::System::new();
        system.refresh_memory();
        let optimized = !settings.native_portable_cpu
            && settings.native_backend != rust_rag_providers::native::ExecutionBackend::Portable
            && rust_rag_providers::native::optimized_cpu_supported()
            && std::env::current_exe()
                .is_ok_and(|p| p.with_file_name("rust-rag-cpu-avx2.exe").is_file());
        manager.library(RecommendationHardware {
            available_ram: hardware::detect_memory(&system).available_bytes,
            logical_threads: hardware::detect_cpu(&system).logical_cores.unwrap_or(1),
            context: settings.native_context_window,
            backend: if optimized {
                CpuBackend::Avx2
            } else {
                CpuBackend::Portable
            },
        })
    })
    .await
}

#[tauri::command]
pub async fn native_model_import(
    state: State<'_, AppState>,
    path: PathBuf,
) -> Result<NativeModel, String> {
    let manager = state.models()?.clone();
    blocking(move || manager.import(&path)).await
}

#[tauri::command]
pub async fn native_model_storage(state: State<'_, AppState>, path: PathBuf) -> Result<(), String> {
    let manager = state.models()?.clone();
    blocking(move || manager.set_storage(&path)).await
}

#[tauri::command]
pub async fn native_model_add_source(
    state: State<'_, AppState>,
    name: String,
    url: String,
    bytes: u64,
    sha256: String,
) -> Result<(), String> {
    let manager = state.models()?.clone();
    blocking(move || {
        manager
            .add_source(CustomSource {
                name,
                url,
                bytes,
                sha256,
            })
            .map(|_| ())
    })
    .await
}

#[tauri::command]
pub async fn native_model_remove(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let manager = state.models()?.clone();
    let selected = {
        let settings = state.settings.lock().map_err(|_| "busy")?;
        if settings.provider == "native" {
            settings.native_model_path.clone()
        } else {
            None
        }
    };
    blocking(move || {
        let model = manager.model(&id)?;
        if let (Some(selected), Some(path)) = (selected, model.path)
            && model.state == rust_rag_model_management::ModelState::Installed
            && (selected == path || std::fs::canonicalize(selected).is_ok_and(|p| p == path))
        {
            return Err(ModelError::Active);
        }
        manager.remove(&id)
    })
    .await
}

#[tauri::command]
pub async fn native_model_setup_online(state: State<'_, AppState>) -> Result<(), String> {
    let settings = state.settings.lock().map_err(|_| "busy")?;
    if settings.setup_completed {
        return Err("offline".into());
    }
    // Grant only native setup downloads, without enabling unrelated network paths.
    state
        .setup_model_downloads
        .store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub async fn native_model_download(
    state: State<'_, AppState>,
    app: AppHandle,
    id: String,
    consent: bool,
) -> Result<NativeModel, String> {
    let manager = state.models()?.clone();
    {
        let settings = state.settings.lock().map_err(|_| "busy")?;
        let setup_permission = !settings.setup_completed
            && state
                .setup_model_downloads
                .load(std::sync::atomic::Ordering::Relaxed);
        if settings.offline_mode && !setup_permission {
            return Err("offline".into());
        }
        if !consent {
            return Err("consent".into());
        }
        manager.set_online(true).map_err(code)?;
    }
    blocking(move || {
        manager.download(&id, consent, |p| {
            let _ = app.emit(
                "rust-rag://native-model-progress",
                serde_json::json!({
                    "id": id, "downloadedBytes": p.downloaded_bytes, "totalBytes": p.total_bytes,
                    "bytesPerSecond": p.bytes_per_second, "etaSeconds": p.eta_seconds
                }),
            );
        })
    })
    .await
}

#[tauri::command]
pub async fn native_model_control(
    state: State<'_, AppState>,
    id: String,
    action: String,
) -> Result<(), String> {
    let cancel = match action.as_str() {
        "pause" => false,
        "cancel" => true,
        _ => return Err("invalidSource".into()),
    };
    let manager = state.models()?.clone();
    blocking(move || manager.control_download(&id, cancel)).await
}
