//! Local GGUF catalog, storage and explicitly authorized downloads.
mod catalog;
mod download;
mod gguf;

pub use catalog::{CATALOG, CatalogEntry};
pub use download::{DownloadControl, DownloadError, DownloadProgress};
pub use gguf::{GgufError, GgufMetadata, inspect};

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use download::{DownloadSource, build_client, partial_metadata_path, transfer, validate_source};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug)]
pub enum ModelError {
    Io(io::Error),
    Metadata(GgufError),
    Download(DownloadError),
    InvalidPath,
    InvalidSource,
    CorruptIndex,
    Missing,
    Busy,
    Active,
    Offline,
    Consent,
    DiskSpace,
    Budget,
    Integrity,
    StorageInUse,
}

impl ModelError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(e) if e.kind() == io::ErrorKind::PermissionDenied => "storagePermission",
            Self::Io(_) => "storageError",
            Self::Metadata(_) => "invalidGguf",
            Self::Download(DownloadError::Paused) => "paused",
            Self::Download(DownloadError::Cancelled) => "cancelled",
            Self::Download(DownloadError::InvalidSource | DownloadError::UnsafeRedirect) => {
                "invalidSource"
            }
            Self::Download(_) => "downloadError",
            Self::InvalidPath => "invalidPath",
            Self::InvalidSource => "invalidSource",
            Self::CorruptIndex => "storageInventory",
            Self::Missing => "missing",
            Self::Busy => "busy",
            Self::Active => "active",
            Self::Offline => "offline",
            Self::Consent => "consent",
            Self::DiskSpace => "diskSpace",
            Self::Budget => "budget",
            Self::Integrity => "integrity",
            Self::StorageInUse => "storageInUse",
        }
    }
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "model storage: {e}"),
            Self::Metadata(e) => write!(f, "invalid GGUF: {e}"),
            Self::Download(e) => write!(f, "model transfer: {e}"),
            other => f.write_str(other.code()),
        }
    }
}

impl std::error::Error for ModelError {}
impl From<io::Error> for ModelError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<GgufError> for ModelError {
    fn from(e: GgufError) -> Self {
        Self::Metadata(e)
    }
}
impl From<DownloadError> for ModelError {
    fn from(e: DownloadError) -> Self {
        Self::Download(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkPermission {
    Disabled,
    Catalog,
    CustomHttps,
}

#[derive(Clone, Debug)]
pub struct ModelOptions {
    pub storage_directory: PathBuf,
    pub network_permission: NetworkPermission,
    pub max_downloads: usize,
    pub max_asset_bytes: u64,
    pub max_managed_bytes: u64,
}

impl ModelOptions {
    pub fn new(storage_directory: PathBuf) -> Self {
        Self {
            storage_directory,
            network_permission: NetworkPermission::Disabled,
            max_downloads: 1,
            max_asset_bytes: 32 << 30,
            max_managed_bytes: 64 << 30,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuBackend {
    Portable,
    Avx2,
}

#[derive(Clone, Copy, Debug)]
pub struct RecommendationHardware {
    pub available_ram: Option<u64>,
    pub logical_threads: usize,
    pub context: usize,
    pub backend: CpuBackend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelState {
    Available,
    Installed,
    Missing,
    Paused,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeModel {
    pub id: String,
    pub name: String,
    pub architecture: String,
    pub parameters: Option<u64>,
    pub quantization: Option<String>,
    pub bytes: u64,
    pub path: Option<PathBuf>,
    pub state: ModelState,
    pub external: bool,
    pub recommended: bool,
    pub repository: Option<String>,
    pub base_model: Option<String>,
    pub license: Option<String>,
    pub estimated_ram_bytes: Option<u64>,
    pub estimated_vram_bytes: Option<u64>,
    pub context_length: Option<u32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeModelLibrary {
    pub storage_path: PathBuf,
    pub models: Vec<NativeModel>,
    pub managed_bytes: u64,
    pub available_disk_bytes: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CustomSource {
    pub name: String,
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct Installed {
    external_path: Option<PathBuf>,
    name: String,
    architecture: String,
    bytes: u64,
    file_type: Option<u32>,
    context_length: Option<u32>,
}

impl Installed {
    fn from_metadata(
        metadata: GgufMetadata,
        fallback: String,
        external_path: Option<PathBuf>,
    ) -> Self {
        Self {
            external_path,
            name: metadata.name.unwrap_or(fallback),
            architecture: metadata.architecture,
            bytes: metadata.bytes,
            file_type: metadata.file_type,
            context_length: metadata.context_length,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Index {
    storage_directory: PathBuf,
    installed: HashMap<String, Installed>,
    custom: HashMap<String, CustomSource>,
}

struct Job {
    control: DownloadControl,
    bytes: u64,
}

struct State {
    index: Index,
    storage: PathBuf,
    _storage_lock: File,
    online: bool,
    jobs: HashMap<String, Job>,
    leases: HashMap<PathBuf, usize>,
}

type DiskProbe = dyn Fn(&Path) -> io::Result<u64> + Send + Sync;

struct Inner {
    index_path: PathBuf,
    _index_lock: File,
    options: ModelOptions,
    state: Mutex<State>,
    available_space: Arc<DiskProbe>,
}

/// Managers sharing a storage directory take an OS file lock. Clones share one inventory.
#[derive(Clone)]
pub struct ModelManager(Arc<Inner>);

impl ModelManager {
    pub fn open(state_directory: &Path, options: ModelOptions) -> Result<Self, ModelError> {
        Self::open_with_disk_probe(state_directory, options, |path| fs2::available_space(path))
    }

    /// Hosts can inject a filesystem capacity probe for sandboxed storage.
    pub fn open_with_disk_probe(
        state_directory: &Path,
        options: ModelOptions,
        available_space: impl Fn(&Path) -> io::Result<u64> + Send + Sync + 'static,
    ) -> Result<Self, ModelError> {
        validate_path(state_directory)?;
        fs::create_dir_all(state_directory)?;
        let state_directory = fs::canonicalize(state_directory)?;
        validate_path(&state_directory)?;
        let index_path = state_directory.join("gguf-inventory.json");
        let index_lock = exclusive_lock(&state_directory.join("gguf-inventory.lock"))?;
        let index = if let Some(file) = regular_metadata(&index_path)? {
            if file.len() > 4 * 1024 * 1024 {
                return Err(ModelError::CorruptIndex);
            }
            let mut bytes = Vec::new();
            File::open(&index_path)?
                .take(4 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)?;
            serde_json::from_slice::<Index>(&bytes).map_err(|_| ModelError::CorruptIndex)?
        } else {
            Index {
                storage_directory: options.storage_directory.clone(),
                installed: HashMap::new(),
                custom: HashMap::new(),
            }
        };
        for (id, custom) in &index.custom {
            validate_id(id)?;
            if *id != format!("custom-{}", custom.sha256) {
                return Err(ModelError::CorruptIndex);
            }
        }
        for (id, item) in &index.installed {
            validate_id(id)?;
            if let Some(path) = &item.external_path {
                validate_path(path)?;
            } else if !index.custom.contains_key(id) && !CATALOG.iter().any(|entry| entry.id == id)
            {
                return Err(ModelError::CorruptIndex);
            }
        }
        let (storage, storage_lock) = open_storage(&index.storage_directory)?;
        // A crash can leave verified bytes at the final name before inventory commit.
        // Recover only transfers with a matching durable completion record.
        for id in CATALOG
            .iter()
            .map(|entry| entry.id)
            .chain(index.custom.keys().map(String::as_str))
        {
            if index.installed.contains_key(id) {
                continue;
            }
            let partial = partial_path(&storage, id);
            let destination = model_path(&storage, id);
            if !partial.try_exists()? && destination.try_exists()? {
                let source = source_for_index(&index, id, NetworkPermission::CustomHttps)?;
                if bytes_on_disk(&destination)? == source.bytes
                    && download::completed_transfer(&partial, &source)?
                {
                    verify_digest(&destination, &source, &DownloadControl::default())?;
                    move_verified(&destination, &partial)?;
                }
            }
        }
        Ok(Self(Arc::new(Inner {
            index_path,
            _index_lock: index_lock,
            options,
            state: Mutex::new(State {
                index,
                storage,
                _storage_lock: storage_lock,
                online: false,
                jobs: HashMap::new(),
                leases: HashMap::new(),
            }),
            available_space: Arc::new(available_space),
        })))
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, ModelError> {
        self.0.state.lock().map_err(|_| ModelError::Busy)
    }

    fn persist(&self, index: &Index) -> Result<(), ModelError> {
        let directory = self.0.index_path.parent().ok_or(ModelError::InvalidPath)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut file, index).map_err(|e| ModelError::Io(io::Error::other(e)))?;
        file.flush()?;
        if file.as_file().metadata()?.len() > 4 * 1024 * 1024 {
            return Err(ModelError::Budget);
        }
        file.as_file().sync_all()?;
        file.persist(&self.0.index_path)
            .map_err(|e| ModelError::Io(e.error))?;
        Ok(())
    }

    /// Turning offline pauses outstanding transfers and preserves resumable data.
    pub fn set_online(&self, online: bool) -> Result<(), ModelError> {
        let mut state = self.lock()?;
        state.online = online;
        if !online {
            for job in state.jobs.values() {
                job.control.pause();
            }
        }
        Ok(())
    }

    pub fn set_storage(&self, directory: &Path) -> Result<(), ModelError> {
        let mut state = self.lock()?;
        if state.index.storage_directory == directory {
            return Ok(());
        }
        if !state.jobs.is_empty()
            || state
                .index
                .installed
                .values()
                .any(|item| item.external_path.is_none())
            || CATALOG
                .iter()
                .map(|entry| entry.id)
                .chain(state.index.custom.keys().map(String::as_str))
                .any(|id| partial_path(&state.storage, id).exists())
        {
            return Err(ModelError::StorageInUse);
        }
        let (storage, storage_lock) = open_storage(directory)?;
        let mut index = state.index.clone();
        index.storage_directory = directory.to_owned();
        self.persist(&index)?;
        state.index = index;
        state.storage = storage;
        state._storage_lock = storage_lock;
        Ok(())
    }

    pub fn add_source(&self, mut source: CustomSource) -> Result<String, ModelError> {
        if self.0.options.network_permission != NetworkPermission::CustomHttps {
            return Err(ModelError::Offline);
        }
        source.name = source.name.trim().into();
        source.sha256 = source.sha256.trim().to_ascii_lowercase();
        let url = reqwest::Url::parse(&source.url).map_err(|_| ModelError::InvalidSource)?;
        if source.name.is_empty()
            || source.name.len() > 120
            || source.name.chars().any(char::is_control)
            || source.url.len() > 2048
            || source.bytes == 0
            || source.bytes > self.0.options.max_asset_bytes
            || source.sha256.len() != 64
            || !source.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(ModelError::InvalidSource);
        }
        validate_source(&DownloadSource {
            url: source.url.clone(),
            bytes: source.bytes,
            sha256: Some(source.sha256.clone()),
            allow_hugging_face_cdn: false,
        })?;
        if let Some(entry) = CATALOG.iter().find(|entry| entry.sha256 == source.sha256) {
            return Ok(entry.id.into());
        }
        let id = format!("custom-{}", source.sha256);
        let mut state = self.lock()?;
        if state.index.custom.contains_key(&id) {
            return Ok(id);
        }
        let mut index = state.index.clone();
        index.custom.insert(id.clone(), source);
        self.persist(&index)?;
        state.index = index;
        Ok(id)
    }

    /// Register an existing GGUF by reference. The inventory never owns this file.
    pub fn import(&self, path: &Path) -> Result<NativeModel, ModelError> {
        let path = local_gguf(path)?;
        let state = self.lock()?;
        let existing = state.index.installed.iter().find_map(|(id, installed)| {
            let current = installed
                .external_path
                .clone()
                .unwrap_or_else(|| model_path(&state.storage, id));
            (current == path).then_some(id.clone())
        });
        if let Some(id) = existing {
            return describe(&state, &id, 4096);
        }
        // Staged files in the owned store cannot be registered as external models.
        if path.starts_with(&state.storage) {
            return Err(ModelError::InvalidPath);
        }
        // Only hash possible catalog matches. Never hold the job lock while reading weights.
        drop(state);
        let metadata = inspect(&path)?;
        let mut id = format!(
            "external-{:x}",
            Sha256::digest(path.as_os_str().as_encoded_bytes())
        );
        if let Some(entry) = CATALOG.iter().find(|entry| entry.bytes == metadata.bytes) {
            let candidate = DownloadSource {
                url: entry.url(),
                bytes: entry.bytes,
                sha256: Some(entry.sha256.into()),
                allow_hugging_face_cdn: true,
            };
            match verify_digest(&path, &candidate, &DownloadControl::default()) {
                Ok(()) => id = entry.id.to_owned(),
                Err(ModelError::Integrity) => {}
                Err(error) => return Err(error),
            }
        }
        let mut state = self.lock()?;
        if path.starts_with(&state.storage) {
            return Err(ModelError::InvalidPath);
        }
        if state.jobs.contains_key(&id) || partial_path(&state.storage, &id).exists() {
            return Err(ModelError::Busy);
        }
        if state.index.installed.contains_key(&id) {
            let current = describe(&state, &id, 4096)?;
            if current.state == ModelState::Installed {
                return Ok(current);
            }
        }
        let fallback = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut index = state.index.clone();
        index.installed.insert(
            id.clone(),
            Installed::from_metadata(metadata, fallback, Some(path)),
        );
        self.persist(&index)?;
        state.index = index;
        describe(&state, &id, 4096)
    }

    pub fn library(
        &self,
        hardware: RecommendationHardware,
    ) -> Result<NativeModelLibrary, ModelError> {
        let state = self.lock()?;
        let mut ids = CATALOG
            .iter()
            .map(|entry| entry.id.to_owned())
            .collect::<Vec<_>>();
        let mut others: Vec<_> = state
            .index
            .custom
            .keys()
            .chain(
                state
                    .index
                    .installed
                    .keys()
                    .filter(|key| key.starts_with("external-")),
            )
            .cloned()
            .collect();
        others.sort_unstable();
        ids.extend(others);
        let mut models = ids
            .iter()
            .map(|id| describe(&state, id, hardware.context))
            .collect::<Result<Vec<_>, _>>()?;
        let disk = (self.0.available_space)(&state.storage).ok();
        let ceiling = match hardware.backend {
            CpuBackend::Avx2 if hardware.logical_threads >= 8 => 4_000_000_000,
            CpuBackend::Avx2 => 1_700_000_000,
            CpuBackend::Portable if hardware.logical_threads >= 8 => 1_700_000_000,
            CpuBackend::Portable => 600_000_000,
        };
        if let Some(model) = models
            .iter_mut()
            .filter(|model| {
                model
                    .parameters
                    .is_some_and(|parameters| parameters <= ceiling)
                    && model
                        .estimated_ram_bytes
                        .zip(hardware.available_ram)
                        .is_some_and(|(needed, available)| needed <= available)
                    && model
                        .context_length
                        .is_some_and(|context| hardware.context <= context as usize)
                    && (model.state == ModelState::Installed
                        || disk.is_some_and(|available| {
                            let partial = bytes_on_disk(&partial_path(&state.storage, &model.id))
                                .unwrap_or(0);
                            model.bytes.saturating_sub(partial) <= available
                        }))
            })
            .max_by_key(|model| model.parameters)
        {
            model.recommended = true;
        }
        Ok(NativeModelLibrary {
            storage_path: state.index.storage_directory.clone(),
            models,
            managed_bytes: managed_bytes(&state)?,
            available_disk_bytes: disk,
        })
    }

    pub fn download(
        &self,
        id: &str,
        consent: bool,
        progress: impl Fn(DownloadProgress),
    ) -> Result<NativeModel, ModelError> {
        validate_id(id)?;
        if !consent {
            return Err(ModelError::Consent);
        }
        let (source, partial, destination, control) = {
            let mut state = self.lock()?;
            if !state.online || self.0.options.network_permission == NetworkPermission::Disabled {
                return Err(ModelError::Offline);
            }
            let source = source_for(&state, id, self.0.options.network_permission)?;
            if state.index.installed.contains_key(id) {
                let model = describe(&state, id, 4096)?;
                if model.state == ModelState::Installed {
                    return Ok(model);
                }
            }
            if state.jobs.contains_key(id) || state.jobs.len() >= self.0.options.max_downloads {
                return Err(ModelError::Busy);
            }
            let partial = partial_path(&state.storage, id);
            let destination = model_path(&state.storage, id);
            let present = bytes_on_disk(&partial)?;
            if regular_metadata(&destination)?.is_some()
                && (present != source.bytes
                    || !same_file::is_same_file(&partial, &destination)?
                    || !download::completed_transfer(&partial, &source)?)
            {
                return Err(ModelError::StorageInUse);
            }
            regular_metadata(&partial_metadata_path(&partial))?;
            let remaining = source.bytes.saturating_sub(present);
            let reserved = state
                .jobs
                .values()
                .fold(0_u64, |total, job| total.saturating_add(job.bytes));
            if source.bytes > self.0.options.max_asset_bytes
                || managed_bytes(&state)?
                    .saturating_add(remaining)
                    .saturating_add(reserved)
                    > self.0.options.max_managed_bytes
            {
                return Err(ModelError::Budget);
            }
            if (self.0.available_space)(&state.storage).map_err(|_| ModelError::DiskSpace)?
                < remaining.saturating_add(reserved)
            {
                return Err(ModelError::DiskSpace);
            }
            let control = DownloadControl::default();
            state.jobs.insert(
                id.into(),
                Job {
                    control: control.clone(),
                    bytes: remaining,
                },
            );
            (source, partial, destination, control)
        };
        let _job = JobGuard {
            manager: self.clone(),
            id,
        };
        let client = build_client()?;
        let network_result = transfer(&client, &source, &partial, &control, progress)
            .map_err(ModelError::from)
            .and_then(|()| verify_digest(&partial, &source, &control));
        // Serialize the final cancellation check and publication with control() and set_online().
        let mut state = self.lock()?;
        if control.is_cancelled() || matches!(network_result, Err(ModelError::Integrity)) {
            remove_if_present(&partial)?;
            remove_if_present(&partial_metadata_path(&partial))?;
        }
        network_result?;
        cancellation(&control)?;
        let metadata = match inspect(&partial) {
            Ok(metadata) => metadata,
            Err(error) => {
                remove_if_present(&partial)?;
                remove_if_present(&partial_metadata_path(&partial))?;
                return Err(error.into());
            }
        };
        if metadata.bytes != source.bytes
            || CATALOG.iter().any(|entry| entry.id == id)
                && (metadata.architecture != CatalogEntry::ARCHITECTURE
                    || metadata.file_type != Some(15))
        {
            remove_if_present(&partial)?;
            remove_if_present(&partial_metadata_path(&partial))?;
            return Err(ModelError::Integrity);
        }
        // Prefer an exclusive same-directory rename. Never copy weights or replace
        // an unrelated destination. Older Unix systems may use link + unlink.
        if !destination.try_exists()? || !same_file::is_same_file(&partial, &destination)? {
            move_verified(&partial, &destination)?;
        }
        let fallback = CATALOG
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.name.to_owned())
            .or_else(|| state.index.custom.get(id).map(|entry| entry.name.clone()))
            .ok_or(ModelError::Missing)?;
        let mut index = state.index.clone();
        index.installed.insert(
            id.into(),
            Installed::from_metadata(metadata, fallback, None),
        );
        if let Err(error) = self.persist(&index) {
            if !partial.try_exists()? {
                move_verified(&destination, &partial)?;
            }
            return Err(error);
        }
        state.index = index;
        let _ = remove_if_present(&partial);
        let _ = remove_if_present(&partial_metadata_path(&partial));
        describe(&state, id, 4096)
    }

    pub fn control_download(&self, id: &str, cancel: bool) -> Result<(), ModelError> {
        validate_id(id)?;
        let state = self.lock()?;
        if let Some(job) = state.jobs.get(id) {
            if cancel {
                job.control.cancel();
            } else {
                job.control.pause();
            }
        } else if cancel
            && (CATALOG.iter().any(|entry| entry.id == id) || state.index.custom.contains_key(id))
        {
            let partial = partial_path(&state.storage, id);
            remove_if_present(&partial)?;
            remove_if_present(&partial_metadata_path(&partial))?;
        } else {
            return Err(ModelError::Missing);
        }
        Ok(())
    }

    /// Keep a lease until the native worker has finished with the request.
    pub fn lease(&self, path: &Path) -> Result<ModelLease, ModelError> {
        let mut state = self.lock()?;
        let path = local_gguf(path)?;
        *state.leases.entry(path.clone()).or_default() += 1;
        Ok(ModelLease {
            manager: self.clone(),
            path,
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), ModelError> {
        validate_id(id)?;
        let mut state = self.lock()?;
        if state.jobs.contains_key(id) {
            return Err(ModelError::Busy);
        }
        let mut index = state.index.clone();
        let installed = index.installed.remove(id);
        if installed.is_none() && index.custom.remove(id).is_none() {
            return Err(ModelError::Missing);
        }
        if let Some(installed) = installed {
            let path = installed
                .external_path
                .clone()
                .unwrap_or_else(|| model_path(&state.storage, id));
            if state.leases.contains_key(&path) {
                return Err(ModelError::Active);
            }
            if installed.external_path.is_none() {
                remove_if_present(&path)?;
            }
        } else {
            let partial = partial_path(&state.storage, id);
            remove_if_present(&partial)?;
            remove_if_present(&partial_metadata_path(&partial))?;
        }
        self.persist(&index)?;
        state.index = index;
        Ok(())
    }

    pub fn model(&self, id: &str) -> Result<NativeModel, ModelError> {
        validate_id(id)?;
        let state = self.lock()?;
        describe(&state, id, 4096)
    }
}

pub struct ModelLease {
    manager: ModelManager,
    path: PathBuf,
}
impl Drop for ModelLease {
    fn drop(&mut self) {
        if let Ok(mut state) = self.manager.lock()
            && let Some(count) = state.leases.get_mut(&self.path)
        {
            *count -= 1;
            if *count == 0 {
                state.leases.remove(&self.path);
            }
        }
    }
}

struct JobGuard<'a> {
    manager: ModelManager,
    id: &'a str,
}
impl Drop for JobGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.manager.lock() {
            state.jobs.remove(self.id);
        }
    }
}

fn validate_id(id: &str) -> Result<(), ModelError> {
    if id.is_empty()
        || id.len() > 85
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        Err(ModelError::InvalidPath)
    } else {
        Ok(())
    }
}

fn validate_path(path: &Path) -> Result<(), ModelError> {
    #[cfg(windows)]
    let local = matches!(path.components().next(), Some(std::path::Component::Prefix(prefix))
        if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)));
    #[cfg(not(windows))]
    let local = !path.as_os_str().as_encoded_bytes().starts_with(b"//");
    if path.is_absolute() && local && !path.as_os_str().as_encoded_bytes().contains(&0) {
        Ok(())
    } else {
        Err(ModelError::InvalidPath)
    }
}

fn local_gguf(path: &Path) -> Result<PathBuf, ModelError> {
    validate_path(path)?;
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gguf"))
    {
        return Err(ModelError::InvalidPath);
    }
    let path = fs::canonicalize(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => ModelError::Missing,
        _ => ModelError::Io(e),
    })?;
    validate_path(&path)?;
    regular_metadata(&path)?.ok_or(ModelError::Missing)?;
    Ok(path)
}

fn regular_metadata(path: &Path) -> Result<Option<fs::Metadata>, ModelError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if metadata.file_attributes() & 0x400 != 0 {
                    return Err(ModelError::InvalidPath);
                }
            }
            Ok(Some(metadata))
        }
        Ok(_) => Err(ModelError::InvalidPath),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn exclusive_lock(path: &Path) -> Result<File, ModelError> {
    regular_metadata(path)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    fs2::FileExt::try_lock_exclusive(&file).map_err(|_| ModelError::Busy)?;
    Ok(file)
}

fn open_storage(directory: &Path) -> Result<(PathBuf, File), ModelError> {
    validate_path(directory)?;
    fs::create_dir_all(directory)?;
    let parent = fs::canonicalize(directory)?;
    validate_path(&parent)?;
    let path = parent.join("native-gguf");
    fs::create_dir_all(&path)?;
    let storage = fs::canonicalize(path)?;
    if storage.parent() != Some(parent.as_path())
        || storage.file_name().is_none_or(|name| name != "native-gguf")
    {
        return Err(ModelError::InvalidPath);
    }
    let lock = exclusive_lock(&storage.join(".lock"))?;
    Ok((storage, lock))
}

fn move_verified(from: &Path, to: &Path) -> io::Result<()> {
    let mut path = tempfile::TempPath::try_from_path(from)?;
    // A failed rename must preserve the original bytes for recovery.
    path.disable_cleanup(true);
    path.persist_noclobber(to).map_err(|error| error.error)
}

fn model_path(root: &Path, id: &str) -> PathBuf {
    root.join(format!("{id}.gguf"))
}
fn partial_path(root: &Path, id: &str) -> PathBuf {
    root.join(format!("{id}.part"))
}
fn bytes_on_disk(path: &Path) -> Result<u64, ModelError> {
    Ok(regular_metadata(path)?.map_or(0, |file| file.len()))
}
fn remove_if_present(path: &Path) -> Result<(), ModelError> {
    if regular_metadata(path)?.is_some() {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn cancellation(control: &DownloadControl) -> Result<(), ModelError> {
    if control.is_cancelled() {
        Err(DownloadError::Cancelled.into())
    } else if control.is_paused() {
        Err(DownloadError::Paused.into())
    } else {
        Ok(())
    }
}

fn verify_digest(
    path: &Path,
    source: &DownloadSource,
    control: &DownloadControl,
) -> Result<(), ModelError> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0_u8; 256 * 1024];
    let mut hash = Sha256::new();
    let mut bytes = 0_u64;
    loop {
        cancellation(control)?;
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        bytes = bytes.saturating_add(read as u64);
        if bytes > source.bytes {
            return Err(ModelError::Integrity);
        }
        hash.update(&buffer[..read]);
    }
    if bytes != source.bytes
        || !source.sha256.as_deref().is_some_and(|expected| {
            expected.eq_ignore_ascii_case(&format!("{:x}", hash.finalize()))
        })
    {
        return Err(ModelError::Integrity);
    }
    Ok(())
}

fn source_for(
    state: &State,
    id: &str,
    permission: NetworkPermission,
) -> Result<DownloadSource, ModelError> {
    source_for_index(&state.index, id, permission)
}

fn source_for_index(
    index: &Index,
    id: &str,
    permission: NetworkPermission,
) -> Result<DownloadSource, ModelError> {
    if let Some(entry) = CATALOG.iter().find(|entry| entry.id == id) {
        return Ok(DownloadSource {
            url: entry.url(),
            bytes: entry.bytes,
            sha256: Some(entry.sha256.into()),
            allow_hugging_face_cdn: true,
        });
    }
    let custom = index.custom.get(id).ok_or(ModelError::Missing)?;
    if permission != NetworkPermission::CustomHttps {
        return Err(ModelError::Offline);
    }
    Ok(DownloadSource {
        url: custom.url.clone(),
        bytes: custom.bytes,
        sha256: Some(custom.sha256.clone()),
        allow_hugging_face_cdn: false,
    })
}

fn describe(state: &State, id: &str, context: usize) -> Result<NativeModel, ModelError> {
    let catalog = CATALOG.iter().find(|entry| entry.id == id);
    let custom = state.index.custom.get(id);
    let installed = state.index.installed.get(id);
    let name = catalog
        .map(|entry| entry.name.into())
        .or_else(|| custom.map(|entry| entry.name.clone()))
        .or_else(|| installed.map(|item| item.name.clone()))
        .ok_or(ModelError::Missing)?;
    let external = installed.is_some_and(|item| item.external_path.is_some());
    let path = installed.map(|item| {
        item.external_path
            .clone()
            .unwrap_or_else(|| model_path(&state.storage, id))
    });
    let status = if let (Some(path), Some(installed)) = (&path, installed) {
        if bytes_on_disk(path).is_ok_and(|size| size == installed.bytes) {
            ModelState::Installed
        } else {
            ModelState::Missing
        }
    } else if bytes_on_disk(&partial_path(&state.storage, id))? > 0 {
        ModelState::Paused
    } else {
        ModelState::Available
    };
    Ok(NativeModel {
        id: id.to_owned(),
        name,
        path,
        state: status,
        external,
        recommended: false,
        architecture: catalog
            .map(|_| CatalogEntry::ARCHITECTURE.to_owned())
            .or_else(|| installed.map(|item| item.architecture.clone()))
            .unwrap_or_default(),
        quantization: catalog
            .map(|_| CatalogEntry::QUANTIZATION.to_owned())
            .or_else(|| {
                installed.and_then(|item| match item.file_type {
                    Some(15) => Some("Q4_K_M".into()),
                    Some(7) => Some("Q8_0".into()),
                    _ => None,
                })
            }),
        parameters: catalog.map(|entry| entry.parameters),
        bytes: installed
            .map(|item| item.bytes)
            .or_else(|| catalog.map(|entry| entry.bytes))
            .or_else(|| custom.map(|entry| entry.bytes))
            .unwrap_or(0),
        repository: catalog.map(|entry| entry.repository.into()).or_else(|| {
            custom
                .and_then(|source| reqwest::Url::parse(&source.url).ok())
                .map(|url| url.origin().ascii_serialization())
        }),
        base_model: catalog.map(|entry| entry.base_model.into()),
        license: catalog.map(|_| CatalogEntry::LICENSE.into()),
        estimated_ram_bytes: catalog.map(|entry| entry.estimated_ram(context)),
        estimated_vram_bytes: catalog.map(|entry| entry.estimated_ram(context)),
        context_length: installed
            .and_then(|item| item.context_length)
            .or_else(|| catalog.map(|entry| entry.context_length)),
    })
}

fn managed_bytes(state: &State) -> Result<u64, ModelError> {
    let mut sum = 0_u64;
    for id in CATALOG
        .iter()
        .map(|entry| entry.id)
        .chain(state.index.custom.keys().map(String::as_str))
    {
        let path = model_path(&state.storage, id);
        let partial = partial_path(&state.storage, id);
        let installed = bytes_on_disk(&path)?;
        let pending = bytes_on_disk(&partial)?;
        sum = sum.saturating_add(installed);
        if installed == 0 || pending == 0 || !same_file::is_same_file(&path, &partial)? {
            sum = sum.saturating_add(pending);
        }
    }
    Ok(sum)
}

#[cfg(test)]
mod tests;
