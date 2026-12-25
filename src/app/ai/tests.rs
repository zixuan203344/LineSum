use super::*;
use config::{Protocol::*, *};
use serde_json::json;

fn configured() -> Settings {
    let mut s = Settings {
        enabled: true,
        ..Settings::default()
    };
    s.add(&PRESETS[0]);
    s
}

#[test]
fn lazy_defaults_and_seventeen_templates() {
    let a = NotebookApp::default();
    assert!(a.ai.is_none() && !a.settings.ai.enabled && a.settings.ai.profiles.is_empty());
    let old: super::super::Settings = serde_json::from_str("{}").unwrap();
    assert!(!old.ai.enabled);
    let mut s = configured();
    let mut seen = std::collections::HashSet::new();
    for preset in PRESETS {
        let id = s.add(preset);
        let profile = s.profile(id).unwrap();
        let url = protocol::endpoint(profile, "demo", false, true).unwrap();
        assert_eq!(url.scheme(), "https");
        assert!(seen.insert(url.host_str().unwrap().to_owned()));
        assert!(
            protocol::endpoint(profile, "", true, false)
                .unwrap()
                .path()
                .ends_with("/models")
        );
    }
    assert_eq!(seen.len(), 17);
    let id = s.add(&CUSTOM);
    assert!(protocol::endpoint(s.profile(id).unwrap(), "m", false, false).is_err());
}

#[test]
fn secrets_and_unsubmitted_editor_text_are_not_persisted() {
    let mut app = NotebookApp::from_document("不应上传的原文".into(), Default::default());
    app.settings.ai = configured();
    app.open_ai();
    let state = app.ai.as_mut().unwrap();
    state
        .keys
        .insert(app.settings.ai.default_id, "session-only-example".into());
    state.new_key = "draft-example".into();
    let json = serde_json::to_string(&app.settings).unwrap();
    for text in ["session-only-example", "draft-example", "不应上传的原文"] {
        assert!(!json.contains(text));
    }
    assert!(state.job.is_none());
}

#[test]
fn per_feature_routes_survive_roundtrip_and_never_silently_fall_back() {
    let mut s = configured();
    let other = s.add(&PRESETS[1]);
    s.routes.insert(
        Task::Correct,
        Route {
            profile: other,
            model: "fine-tuned".into(),
            prompt: "保留税率".into(),
        },
    );
    let s2: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(s2.resolve(Task::Correct).unwrap().1, "fine-tuned");
    assert_eq!(s2.resolve(Task::Correct).unwrap().0.id, other);
    assert_eq!(s2.resolve(Task::Analyze).unwrap().0.id, s.default_id);
    assert!(s2.prompt(Task::Correct).contains("保留税率"));
    assert!(!s2.prompt(Task::Chat).contains("保留税率"));
    s.profiles.pop();
    assert!(s.resolve(Task::Correct).is_err());
    s.enabled = false;
    assert!(s.resolve(Task::Chat).is_err());
}

#[test]
fn endpoint_rules_and_auth_headers() {
    let mut s = configured();
    let p = &mut s.profiles[0];
    let prior = p.target();
    for bad in [
        "http://example.com",
        "https://user:pw@example.net",
        "https://example.com/?key=x",
        "file:///c:/test",
        "https://a.example/v1/chat/completions",
        "https://example.org/#frag",
    ] {
        assert!(protocol::base_url(bad).is_err(), "{bad}");
    }
    p.base = "http://127.0.0.1:8080/v1/".into();
    assert_ne!(prior, p.target());
    p.protocol = Gemini;
    let url = protocol::endpoint(p, "models/demo", false, true).unwrap();
    assert_eq!(
        url.as_str(),
        "http://127.0.0.1:8080/v1/models/demo:streamGenerateContent?alt=sse"
    );
    assert!(protocol::endpoint(p, "../../test", false, false).is_err());
    assert!(protocol::headers(Chat, "a\r\nb", false).is_err());
    for (kind, header) in [
        (Chat, "Authorization: Bearer "),
        (Responses, "Authorization: Bearer "),
        (Messages, "x-api-key: "),
        (Gemini, "x-goog-api-key: "),
    ] {
        assert!(
            protocol::headers(kind, "example", false)
                .unwrap()
                .contains(header)
        );
        let bytes = protocol::payload(kind, "mock", "prompt", "提取", None, false).unwrap();
        let body = String::from_utf8(bytes).unwrap();
        assert!(body.contains("提取") && body.contains("prompt") && !body.contains("example"));
    }
}

fn decode(p: Protocol, raw: &str) -> Result<String, String> {
    let mut text = String::new();
    let mut decoder = protocol::Decoder::default();
    for b in raw.as_bytes().chunks(2) {
        decoder.feed(p, b, |v| text.push_str(&v))?;
    }
    decoder.finish(p, |v| text.push_str(&v))?;
    Ok(text)
}

#[test]
fn complete_json_and_streams_ignore_internal_reasoning_and_repeated_final_content() {
    for (protocol, body) in [
        (
            Chat,
            json!({"choices":[{"message":{"reasoning_content":"不显示","content":"输出"}}]}),
        ),
        (
            Responses,
            json!({"output":[{"content":[{"type":"output_text","text":"输出"}]}]}),
        ),
        (
            Messages,
            json!({"content":[{"type":"thinking","text":"不显示"},{"type":"text","text":"输出"}]}),
        ),
        (
            Gemini,
            json!({"candidates":[{"content":{"parts":[{"text":"不显示","thought":true},{"text":"输出"}]}}]}),
        ),
    ] {
        assert_eq!(decode(protocol, &body.to_string()).unwrap(), "输出");
    }
    assert_eq!(
        decode(
            Chat,
            "data: {\"choices\":[{\"delta\":{\"content\":\"结果\"}}]}\r\n\r\ndata: [DONE]\n"
        )
        .unwrap(),
        "结果"
    );
    assert_eq!(decode(Responses,"data: {\"type\":\"response.output_text.delta\",\"delta\":\"回答\"}\ndata: {\"type\":\"response.completed\",\"response\":{\"output_text\":\"回答\"}}\n").unwrap(),"回答");
    assert_eq!(decode(Messages,"event: content_block_delta\ndata: {\"delta\":{\"text\":\"答案\"}}\n\ndata: {\"type\":\"message_stop\"}\n").unwrap(),"答案");
    assert_eq!(decode(Gemini,"data: {\"candidates\":[{\"finishReason\":\"STOP\",\"content\":{\"parts\":[{\"text\":\"答案\"}]}}]}\n").unwrap(),"答案");
    assert!(
        decode(
            Chat,
            "data: {\"choices\":[{\"delta\":{\"content\":\"未完成\"}}]}"
        )
        .is_err()
    );
    assert!(decode(Chat, "{\"error\":{\"message\":\"oops\"}}").is_err());
    assert!(decode(Messages, "{}").is_err());
    assert!(protocol::model_list(b"{}").is_err());
    assert_eq!(
        protocol::model_list(br#"{"models":[{"name":"models/abc"}]}"#).unwrap(),
        ["abc"]
    );
    assert_eq!(
        protocol::model_list(br#"{"data":[{"id":"first"},{"id":"first"}]}"#).unwrap(),
        ["first"]
    );
}

#[test]
fn preview_only_selected_text_no_automatic_writes_or_locked_changes() {
    let ctx = egui::Context::default();
    let mut app = NotebookApp::from_document("隐藏内容\n金额 200\n3".into(), Default::default());
    app.document_path = PathBuf::new();
    app.selection = 5..11;
    app.open_ai();
    assert!(app.ai.is_none());
    app.settings.ai = configured();
    app.open_ai();
    let r = &mut app.ai.as_mut().unwrap().review;
    assert_eq!(r.input, "金额 200");
    r.output = "金额=200".into();
    r.completed = true;
    assert_eq!(app.document, "隐藏内容\n金额 200\n3");
    app.book.locks.insert(1);
    assert!(app.write_ai_result(&ctx, false).is_err());
    app.book.locks.clear();
    app.write_ai_result(&ctx, false).unwrap();
    assert_eq!(app.document, "隐藏内容\n金额=200\n3");
    assert!(app.write_ai_result(&ctx, false).is_err());
}

#[test]
fn dictated_sum_can_be_reviewed_by_ai_without_overwriting_later_dictation() {
    let ctx = egui::Context::default();
    for later_edit in [false, true] {
        let mut app = NotebookApp::from_document("其他账目\n".into(), Default::default());
        app.document_path.clear();
        app.settings.ai = configured();
        app.settings.speech.enabled = true;
        let expression = app.speech.simulate_dictation(&[
            "下面开始加法运算，我报数字你求和",
            "五二，二六",
            "八百五十六",
        ]);
        assert_eq!(expression, "52+26+856");
        app.insert_speech(&ctx, &expression);
        app.open_ai();
        let state = app.ai.as_mut().unwrap();
        let request =
            protocol::payload(Chat, "mock", "求和", &state.review.input, None, false).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&request).unwrap();
        assert_eq!(body["messages"][1]["content"], "52+26+856");

        // Deliver a simulated reply through the normal background-job channel.
        let (tx, rx) = mpsc::channel();
        state.job = Some(Job {
            purpose: Purpose::Ask,
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            deadline: Instant::now() + Duration::from_secs(30),
        });
        if later_edit {
            // Extending the last number leaves the entire original range intact.
            let extra = app.speech.simulate_dictation(&["六"]);
            app.insert_speech(&ctx, &extra);
        }
        let reply = json!({"choices":[{"message":{"content":"934"}}]});
        tx.send(Message::Text(decode(Chat, &reply.to_string()).unwrap()))
            .unwrap();
        tx.send(Message::Done(Ok(vec![]))).unwrap();
        let state = app.ai.as_mut().unwrap();
        state.poll(&ctx);
        assert!(state.review.completed);
        if later_edit {
            assert!(app.write_ai_result(&ctx, false).is_err());
            assert_eq!(app.document, "其他账目\n52+26+8566");
        } else {
            assert_eq!(app.document, "其他账目\n52+26+856");
            app.write_ai_result(&ctx, true).unwrap();
            assert_eq!(app.document, "其他账目\n52+26+856\n934");
        }
    }
}

#[test]
fn cancellation_discards_late_results_and_disabled_will_not_start() {
    let mut state = State::default();
    let ctx = egui::Context::default();
    assert!(
        state
            .start(&ctx, &Settings::default(), Purpose::Ask)
            .is_err()
    );
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    state.job = Some(Job {
        rx,
        purpose: Purpose::Ask,
        cancel: cancel.clone(),
        deadline: Instant::now() + Duration::from_secs(1),
    });
    state.cancel("取消");
    assert!(cancel.load(Ordering::Relaxed));
    assert!(tx.send(Message::Text("stale".into())).is_err());
    assert!(!state.review.completed);
}

#[test]
fn settings_and_assistant_render_without_connecting() {
    let ctx = egui::Context::default();
    let mut s = configured();
    let mut state = None;
    for page in 0..4 {
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                settings_ui(ui, &mut s, &mut state);
            });
            let st = state.as_mut().unwrap();
            st.page = page;
            st.review_ui(ctx, &s);
            assert!(st.job.is_none());
        });
    }
}

#[cfg(windows)]
#[test]
fn loopback_exercises_winhttp_without_any_provider_account() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = server.local_addr().unwrap();
    let _server = std::thread::spawn(move || {
        let (mut tcp, _) = server.accept().unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        let mut received = Vec::new();
        let mut buf = [0; 2048];
        loop {
            let n = tcp.read(&mut buf).unwrap();
            assert_ne!(n, 0);
            received.extend_from_slice(&buf[..n]);
            if received.windows(4).any(|c| c == b"\r\n\r\n") && received.ends_with(b"}") {
                break;
            }
        }
        let raw = String::from_utf8(received).unwrap();
        assert!(raw.starts_with("POST /v1/chat/completions "));
        assert!(raw.contains("示例输入"));
        let reply =
            "data: {\"choices\":[{\"delta\":{\"content\":\"测试成功\"}}]}\n\ndata: [DONE]\n\n";
        write!(tcp,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.len(),reply).unwrap();
    });
    let mut p = configured().profiles.remove(0);
    p.base = format!("http://{addr}/v1");
    let call = Call {
        purpose: Purpose::Ask,
        profile: p,
        key: String::new(),
        text: "示例输入".into(),
        instruction: "测试".into(),
        image: None,
        timeout: 5,
        stream: true,
    };
    let mut output = String::new();
    call.run(&AtomicBool::new(false), |v| output.push_str(&v))
        .unwrap();
    assert_eq!(output, "测试成功");
}
