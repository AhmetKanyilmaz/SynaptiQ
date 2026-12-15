use super::*;
use gguf::tests::fixture;

fn options(root: &Path) -> ModelOptions {
    let mut options = ModelOptions::new(root.join("models"));
    options.network_permission = NetworkPermission::CustomHttps;
    options
}

fn hardware() -> RecommendationHardware {
    RecommendationHardware {
        available_ram: Some(8 << 30),
        logical_threads: 8,
        context: 4096,
        backend: CpuBackend::Avx2,
    }
}

#[test]
fn offline_consent_disk_budget_and_traversal_precede_network() {
    let root = tempfile::tempdir().unwrap();
    let mut opts = options(root.path());
    opts.max_asset_bytes = CATALOG[0].bytes;
    let manager = ModelManager::open_with_disk_probe(root.path(), opts, |_| Ok(0)).unwrap();
    let id = CATALOG[0].id;
    assert!(matches!(
        manager.download(id, true, |_| panic!()),
        Err(ModelError::Offline)
    ));
    manager.set_online(true).unwrap();
    assert!(matches!(
        manager.download(id, false, |_| panic!()),
        Err(ModelError::Consent)
    ));
    assert!(matches!(
        manager.download(id, true, |_| panic!()),
        Err(ModelError::DiskSpace)
    ));
    assert!(matches!(
        manager.download(CATALOG[1].id, true, |_| panic!()),
        Err(ModelError::Budget)
    ));
    assert!(matches!(
        manager.remove("../file"),
        Err(ModelError::InvalidPath)
    ));
    assert!(
        !manager
            .library(hardware())
            .unwrap()
            .models
            .iter()
            .any(|m| m.recommended)
    );
}

#[test]
fn external_reference_is_durable_and_leased_without_copy_or_delete() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Örnek dosya.gguf");
    let open = || ModelManager::open(root.path(), options(root.path()));
    let manager = open().unwrap();
    assert!(matches!(open(), Err(ModelError::Busy)));
    fs::write(&path, b"GGUF").unwrap();
    assert!(matches!(
        manager.import(&path),
        Err(ModelError::Metadata(_))
    ));
    fs::write(&path, fixture()).unwrap();
    let model = manager.import(&path).unwrap();
    assert!(model.external);
    assert_eq!(model.id, manager.import(&path).unwrap().id);
    assert_eq!(manager.library(hardware()).unwrap().managed_bytes, 0);
    drop(manager);
    let manager = open().unwrap();
    let lease = manager.lease(&path).unwrap();
    assert!(matches!(manager.remove(&model.id), Err(ModelError::Active)));
    drop(lease);
    manager.remove(&model.id).unwrap();
    assert_eq!(fs::read(&path).unwrap(), fixture());
    manager.import(&path).unwrap();
    fs::rename(&path, root.path().join("moved.gguf")).unwrap();
    assert_eq!(manager.model(&model.id).unwrap().state, ModelState::Missing);
    assert!(matches!(manager.lease(&path), Err(ModelError::Missing)));
    let moved = root.path().join("moved.gguf");
    manager.import(&moved).unwrap();
    assert!(manager.lease(&moved).is_ok());
}

fn stage(manager: &ModelManager, bytes: &[u8], expected: &[u8]) -> String {
    let source = CustomSource {
        name: "Example".into(),
        url: "https://example.org/model.gguf".into(),
        bytes: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(expected)),
    };
    let id = manager.add_source(source.clone()).unwrap();
    assert_eq!(manager.add_source(source).unwrap(), id);
    let state = manager.lock().unwrap();
    let source = source_for(&state, &id, NetworkPermission::CustomHttps).unwrap();
    download::stage_complete(&source, &partial_path(&state.storage, &id), bytes);
    id
}

#[test]
fn verify_before_publication_and_avoid_duplicate_transfers() {
    let root = tempfile::tempdir().unwrap();
    let manager = ModelManager::open(root.path(), options(root.path())).unwrap();
    manager.set_online(true).unwrap();
    let invalid = stage(&manager, &fixture(), b"different");
    assert!(matches!(
        manager.download(&invalid, true, |_| {}),
        Err(ModelError::Integrity)
    ));
    assert_eq!(
        manager.model(&invalid).unwrap().state,
        ModelState::Available
    );
    let malformed = stage(&manager, b"GGUF", b"GGUF");
    assert!(matches!(
        manager.download(&malformed, true, |_| {}),
        Err(ModelError::Metadata(_))
    ));
    let id = stage(&manager, &fixture(), &fixture());
    assert_eq!(manager.model(&id).unwrap().state, ModelState::Paused);
    assert!(matches!(
        manager.set_storage(&root.path().join("other")),
        Err(ModelError::StorageInUse)
    ));
    let model = manager
        .download(&id, true, |p| {
            assert_eq!(p.downloaded_bytes, p.total_bytes);
            assert!(matches!(
                manager.download(&id, true, |_| panic!()),
                Err(ModelError::Busy)
            ));
        })
        .unwrap();
    assert_eq!(model.state, ModelState::Installed);
    assert_eq!(
        manager.library(hardware()).unwrap().managed_bytes,
        model.bytes
    );
    assert_eq!(
        manager.download(&id, true, |_| panic!()).unwrap().path,
        model.path
    );
    let path = model.path.unwrap();
    let lease = manager.lease(&path).unwrap();
    assert!(matches!(manager.remove(&id), Err(ModelError::Active)));
    drop(lease);
    manager.remove(&id).unwrap();
    assert!(!path.exists());
    manager.set_storage(&root.path().join("other")).unwrap();
}

#[test]
fn offline_transition_pauses_and_cancellation_discards_staged_bytes() {
    let root = tempfile::tempdir().unwrap();
    let manager = ModelManager::open(root.path(), options(root.path())).unwrap();
    manager.set_online(true).unwrap();
    let id = stage(&manager, &fixture(), &fixture());
    assert_eq!(
        manager
            .download(&id, true, |_| manager.set_online(false).unwrap())
            .unwrap_err()
            .code(),
        "paused"
    );
    assert_eq!(manager.model(&id).unwrap().state, ModelState::Paused);
    manager.set_online(true).unwrap();
    assert_eq!(
        manager
            .download(&id, true, |_| manager.control_download(&id, true).unwrap())
            .unwrap_err()
            .code(),
        "cancelled"
    );
    assert_eq!(manager.library(hardware()).unwrap().managed_bytes, 0);
}

#[test]
fn recommendations_account_for_ram_context_and_cpu_backend() {
    let root = tempfile::tempdir().unwrap();
    let manager =
        ModelManager::open_with_disk_probe(root.path(), options(root.path()), |_| Ok(16 << 30))
            .unwrap();
    let choice = |hw| {
        manager
            .library(hw)
            .unwrap()
            .models
            .into_iter()
            .find(|m| m.recommended)
            .map(|m| m.id)
    };
    assert_eq!(choice(hardware()).as_deref(), Some("qwen3-4b"));
    assert_eq!(
        choice(RecommendationHardware {
            backend: CpuBackend::Portable,
            ..hardware()
        })
        .as_deref(),
        Some("qwen3-1-7b")
    );
    assert!(
        choice(RecommendationHardware {
            available_ram: None,
            ..hardware()
        })
        .is_none()
    );
    assert!(
        choice(RecommendationHardware {
            context: 65536,
            ..hardware()
        })
        .is_none()
    );
}

#[test]
#[ignore = "requires an existing Qwen3-4B GGUF in RUST_RAG_TEST_GGUF"]
fn real_gguf_import() {
    let path = PathBuf::from(std::env::var_os("RUST_RAG_TEST_GGUF").unwrap());
    let root = tempfile::tempdir().unwrap();
    let manager = ModelManager::open(root.path(), options(root.path())).unwrap();
    let started = std::time::Instant::now();
    let model = manager.import(&path).unwrap();
    eprintln!(
        "import_ms={} catalog_match={}",
        started.elapsed().as_millis(),
        model.id == CATALOG[2].id
    );
    assert_eq!(model.architecture, "qwen3");
    assert_eq!(model.bytes, CATALOG[2].bytes);
    assert_eq!(model.quantization.as_deref(), Some("Q4_K_M"));
    assert!(model.external);
    assert_eq!(model.path, Some(fs::canonicalize(&path).unwrap()));
    assert_eq!(manager.library(hardware()).unwrap().managed_bytes, 0);
    manager.remove(&model.id).unwrap();
    assert!(path.is_file());
}

#[test]
fn exclusive_move_preserves_bytes_on_collision_and_recovers_after_crash() {
    let root = tempfile::tempdir().unwrap();
    let open = || ModelManager::open(root.path(), options(root.path())).unwrap();
    let manager = open();
    let id = stage(&manager, &fixture(), &fixture());
    let storage = manager.lock().unwrap().storage.clone();
    let partial = partial_path(&storage, &id);
    let destination = model_path(&storage, &id);
    fs::write(&destination, b"unrelated").unwrap();
    assert!(move_verified(&partial, &destination).is_err());
    assert_eq!(fs::read(&destination).unwrap(), b"unrelated");
    assert_eq!(fs::read(&partial).unwrap(), fixture());
    fs::remove_file(&destination).unwrap();
    move_verified(&partial, &destination).unwrap();
    assert!(!partial.exists());
    drop(manager); // crash between moving the file and committing the inventory
    let manager = open();
    assert_eq!(manager.model(&id).unwrap().state, ModelState::Paused);
    assert!(!destination.exists());
    manager.set_online(true).unwrap();
    let installed = manager
        .download(&id, true, |p| assert_eq!(p.downloaded_bytes, p.total_bytes))
        .unwrap();
    assert_eq!(installed.state, ModelState::Installed);
    assert!(!partial.exists());
    assert_eq!(fs::read(&destination).unwrap(), fixture());
}

#[test]
fn independent_inventories_cannot_share_a_writable_store() {
    let root = tempfile::tempdir().unwrap();
    let first = ModelManager::open(&root.path().join("one"), options(root.path())).unwrap();
    let second = || ModelManager::open(&root.path().join("two"), options(root.path()));
    assert!(matches!(second(), Err(ModelError::Busy)));
    drop(first);
    assert!(second().is_ok());
}
