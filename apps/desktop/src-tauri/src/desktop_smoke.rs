//! Opt-in Windows command/event acceptance test. No user database, webview or network.
use super::*;
use rust_rag_providers::native::{ExecutionBackend, NativeEngine};
use tauri::{Listener, Manager};

#[test]
#[ignore = "requires trusted local workers, both GGUFs, E5 and Midas_Final.pdf"]
fn offline_desktop_turns() {
    let path = |key| PathBuf::from(std::env::var_os(key).unwrap());
    let root = std::env::temp_dir().join(format!("rag-turns-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let app = tauri::test::mock_app();
    let handle = app.handle();
    let settings = DesktopSettings {
        provider: "native".into(),
        native_model_path: Some(path("RUST_RAG_TEST_SMALL")),
        native_backend: ExecutionBackend::Avx2,
        temperature: 0.0,
        setup_completed: true,
        ..DesktopSettings::default()
    };
    let state = AppState::new(root.clone(), settings);
    assert!(
        state
            .native_engine
            .set(NativeEngine::with_windows_workers(
                Duration::from_secs(60),
                Default::default(),
                path("RUST_RAG_TEST_AVX2"),
                path("RUST_RAG_TEST_CUDA")
            ))
            .is_ok()
    );
    assert!(app.manage(state));
    let state = app.state::<AppState>();
    let (tx, rx) = std::sync::mpsc::channel();
    handle.listen(CHAT_EVENT, move |evt| {
        let _ = tx.send(serde_json::from_str::<serde_json::Value>(evt.payload()).unwrap());
    });
    let run = |n: usize, question: &str, ids: Vec<String>, scope: Vec<String>, stop: bool| {
        let g = format!("gen-{n}");
        let request = ChatRequest {
            mode: if n >= 6 && n != 11 && n != 12 {
                ChatMode::FullContext
            } else {
                ChatMode::Automatic
            },
            scope_ids: scope,
            previous_document: n > 2,
            document_ids: ids,
            generation_id: g.clone(),
            workspace_id: "default".into(),
            conversation_id: "smoke".into(),
            user_message_id: format!("user-{n}"),
            assistant_message_id: format!("answer-{n}"),
            edit_message_id: None,
            question: question.into(),
            confirm_remote: false,
            model: "local".into(),
            provider: Some("native".into()),
        };
        let chat =
            tauri::async_runtime::block_on(start_chat(handle.clone(), state.clone(), request))
                .unwrap();
        let mut tokens = 0;
        let mut searched = false;
        let mut cancelled = false;
        let mut preparations = 0;
        loop {
            let event = rx.recv_timeout(Duration::from_secs(120)).unwrap();
            if event["generationId"] != g {
                continue;
            }
            match event["kind"].as_str().unwrap() {
                "text" => tokens += 1,
                "searchingDocuments" => searched = true,
                "nativePreparing" if !stop => preparations += 1,
                "nativePreparing" | "nativeEvaluating" if stop && !cancelled => {
                    cancel_chat(state.clone(), g.clone()).unwrap();
                    cancelled = true;
                }
                "completed" => {
                    assert!(!stop && tokens > 0);
                    if n == 11 || n == 12 {
                        assert!(
                            preparations >= 2,
                            "automatic full context must count before generation"
                        );
                    }
                    assert_eq!(searched, chat.documents);
                    let citations = event["answer"]["citations"].as_array().unwrap();
                    if searched && n <= 3 {
                        assert!(
                            citations
                                .iter()
                                .any(|c| c["pageNumber"] == 1 && c["contextOnly"] == false)
                        );
                    } else if !searched {
                        assert!(citations.is_empty());
                    }
                    break;
                }
                "stopped" => {
                    assert!(stop && cancelled);
                    break;
                }
                "error" if n == 6 => {
                    assert!(
                        event["error"]
                            .as_str()
                            .unwrap()
                            .contains("full context requires")
                    );
                    break;
                }
                "error" => panic!("generation failed: {}", event["error"]),
                _ => {}
            }
        }
        eprintln!("turn {n} text events={tokens}, searched={searched}, cancelled={cancelled}");
        chat
    };
    Store::open(&state.database_path)
        .unwrap()
        .create_conversation("smoke", "default", "New conversation")
        .unwrap();
    run(1, "Merhaba", vec![], vec![], false);
    let cache = "multilingual-e5-small";
    let destination = root.join("models").join(cache);
    fs::create_dir_all(destination.join("onnx")).unwrap();
    for file in [
        "config.json",
        "special_tokens_map.json",
        "tokenizer.json",
        "tokenizer_config.json",
        "onnx/model.onnx",
        ".integrity-sha256",
    ] {
        fs::hard_link(
            path("RUST_RAG_TEST_EMBEDDINGS").join(cache).join(file),
            destination.join(file),
        )
        .unwrap();
    }
    let result = tauri::async_runtime::block_on(index_documents(
        handle.clone(),
        state.clone(),
        "index".into(),
        "default".into(),
        vec![path("RUST_RAG_TEST_PDF")],
        false,
    ))
    .unwrap();
    let id = result[0].document_id.clone().unwrap();
    {
        let mut settings = settings_lock(&state).unwrap();
        settings.native_backend = ExecutionBackend::Automatic;
        settings.native_model_path = Some(path("RUST_RAG_TEST_GGUF"));
    }
    let chat = run(
        2,
        "Bu PDFyi hazirlayanlar kim?",
        vec![id.clone()],
        vec![],
        false,
    );
    assert_eq!(chat.scope[0].document_id, id);
    let reload = || {
        conversation_message_payloads(
            &Store::open(&state.database_path).unwrap(),
            "default",
            "smoke",
        )
        .unwrap()
    };
    let messages = reload();
    assert_eq!(messages[2].attachments[0].document_id, id);
    assert_eq!(messages[3].citations[0].document_id, id);
    run(
        3,
        "Hazirlayanlari soyle",
        vec![],
        vec![
            messages[2].chat.as_ref().unwrap().scope[0]
                .document_id
                .clone(),
        ],
        false,
    );
    {
        let mut settings = settings_lock(&state).unwrap();
        settings.native_backend = ExecutionBackend::Portable;
        settings.native_model_path = Some(path("RUST_RAG_TEST_SMALL"));
    }
    run(4, "Python nedir?", vec![], vec![id.clone()], true);
    assert_eq!(reload()[7].status, "cancelled");
    {
        let mut settings = settings_lock(&state).unwrap();
        settings.native_backend = ExecutionBackend::Automatic;
        settings.native_model_path = Some(path("RUST_RAG_TEST_GGUF"));
        settings.max_output_tokens = 2;
    }
    run(5, "Merhaba", vec![], vec![], false);
    assert!(reload()[9].content.contains("output limit"));
    {
        let mut settings = settings_lock(&state).unwrap();
        settings.max_output_tokens = 128;
    }
    let original = run(6, "Bu belgede ne var?", vec![id.clone()], vec![], false);
    assert_eq!(original.mode, ChatMode::FullContext);
    let fallback = run(12, "Tum belgeyi listele.", vec![id], vec![], false);
    assert_eq!(fallback.mode, ChatMode::Automatic);
    let fixture_dir = path("RUST_RAG_INVOICE_FIXTURES");
    for (n, name) in [
        (7, "ordinary.pdf"),
        (8, "single.pdf"),
        (9, "multi.pdf"),
        (10, "transcript.pdf"),
    ] {
        let indexed = tauri::async_runtime::block_on(index_documents(
            handle.clone(),
            state.clone(),
            format!("fixture-{n}"),
            "default".into(),
            vec![fixture_dir.join(name)],
            false,
        ))
        .unwrap();
        let fixture_id = indexed[0].document_id.clone().unwrap();
        let chat = run(
            n,
            "Bu belgede ne var?",
            vec![fixture_id.clone()],
            vec![],
            false,
        );
        assert_eq!(chat.mode, ChatMode::FullContext);
        if n == 9 {
            let automatic = run(11, "Tum urunleri listele.", vec![fixture_id], vec![], false);
            assert_eq!(automatic.mode, ChatMode::Automatic);
            assert!(automatic.documents);
        }
    }
    drop(app);
    fs::remove_dir_all(root).unwrap();
}
