//! Explicit opt-in CDN acceptance check. Run pause and resume in separate processes.
use rust_rag_model_management::{
    DownloadError, ModelError, ModelManager, ModelOptions, ModelState, NetworkPermission, inspect,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(
        args.next()
            .ok_or("supply an isolated absolute test directory")?,
    );
    let mode = args.next().ok_or("choose pause, resume or verify")?;
    let id = "qwen3-0-6b";
    let mut options = ModelOptions::new(root.join("models"));
    options.network_permission = NetworkPermission::Catalog;
    let manager = ModelManager::open(&root, options)?;
    let before = manager.model(id)?;
    println!("initial_status={:?}", before.state);
    if mode == "verify" {
        assert_eq!(before.state, ModelState::Installed);
        let path = before.path.unwrap();
        let metadata = inspect(&path)?;
        let entry = &rust_rag_model_management::CATALOG[0];
        assert_eq!(entry.id, id);
        assert_eq!(metadata.context_length, Some(entry.context_length));
        assert_eq!(metadata.architecture, "qwen3");
        assert_eq!(metadata.file_type, Some(15));
        assert_eq!(metadata.bytes, entry.bytes);
        println!("offline metadata={metadata:?}");
        return Ok(());
    }
    let pause = mode == "pause";
    if !pause && mode != "resume" {
        return Err("choose pause, resume or verify".into());
    }
    if pause {
        assert_ne!(before.state, ModelState::Installed);
    } else {
        assert_eq!(before.state, ModelState::Paused);
    }
    manager.set_online(true)?;
    let first = AtomicBool::new(true);
    let result = manager.download(id, true, |p| {
        if first.swap(false, Ordering::Relaxed) && !pause {
            println!("resume_offset={}", p.downloaded_bytes);
        }
        println!(
            "bytes={}/{} speed={} eta={:?}",
            p.downloaded_bytes, p.total_bytes, p.bytes_per_second, p.eta_seconds
        );
        if pause && p.downloaded_bytes >= 8 * 1024 * 1024 {
            manager.control_download(id, false).unwrap();
        }
    });
    if pause {
        match result {
            Err(ModelError::Download(DownloadError::Paused)) => {
                assert_eq!(manager.model(id)?.state, ModelState::Paused)
            }
            Err(e) => return Err(e.into()),
            Ok(_) => return Err("transfer did not pause".into()),
        }
    } else {
        assert_eq!(result?.state, ModelState::Installed);
    }
    Ok(())
}
