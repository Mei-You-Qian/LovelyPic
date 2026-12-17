#![cfg(feature = "transport")]

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use lovely_ws_gpui::{TransportClient, WorkstationConfig, WorkstationEvent};
use lovely_ws_proto::{
    ArtifactKind, ArtifactPush, CaseClosing, CaseClosingAck, DatasetCatalogRequest,
    DatasetCatalogResponse, DatasetColumn, DatasetModuleInfo, DatasetRenderHint, EvidenceOpen,
    FindingPush, FlagPush, HashScope, IocKind, IocPush, JobProgress, JobStatus, JumpLocator,
    METHOD_DATASET_CATALOG, ModePreset, ModeSync, PROTOCOL_VERSION, PinPush, RelayRequest, RpcId,
    RpcNotification, RpcRequest, RpcResponse, SessionDiscovery, SessionHello, SessionWelcome,
    Severity, ThemeId, ThemeSync, TimelinePush, ToolFramework, ViewJump, WireMessage, error_codes,
    methods, write_session_discovery,
};
use serde_json::json;
use tungstenite::Message;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};

fn accept_mock_ws(
    listener: &TcpListener,
    expected_token: &str,
) -> tungstenite::WebSocket<std::net::TcpStream> {
    let (stream, _addr) = listener.accept().expect("accept TCP");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set read timeout");
    let expected_header = format!("Bearer {expected_token}");
    let auth_ok = Arc::new(AtomicBool::new(false));
    let auth_flag = Arc::clone(&auth_ok);

    let ws = tungstenite::accept_hdr(
        stream,
        move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
            if req
                .headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                == Some(expected_header.as_str())
            {
                auth_flag.store(true, Ordering::SeqCst);
            }
            Ok(resp)
        },
    )
    .expect("WS handshake");

    assert!(auth_ok.load(Ordering::SeqCst), "missing/wrong Bearer token");
    ws
}

fn read_wire(ws: &mut tungstenite::WebSocket<std::net::TcpStream>) -> WireMessage {
    loop {
        match ws.read().expect("read WS frame") {
            Message::Text(txt) => {
                return WireMessage::decode_frame(txt.as_bytes()).expect("decode wire");
            }
            Message::Ping(p) => {
                ws.send(Message::Pong(p)).expect("send pong");
            }
            other => panic!("unexpected WS message: {other:?}"),
        }
    }
}

fn write_wire(ws: &mut tungstenite::WebSocket<std::net::TcpStream>, msg: WireMessage) {
    let encoded = msg.encode_frame().expect("encode wire");
    ws.send(Message::Text(encoded)).expect("send WS frame");
}

#[test]
fn gpui_transport_live_mock_ws_roundtrip() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let token = "tok-gpui-bridge-test-8888";

    let tmp_dir = tempfile::tempdir().unwrap();
    let discovery = SessionDiscovery {
        protocol_version: PROTOCOL_VERSION,
        session_id: "sess-gpui-1".into(),
        http_url: format!("http://{addr}"),
        ws_url: format!("ws://{addr}/ws"),
        token: token.into(),
        pid: 9001,
        case_id: Some("case-stego".into()),
        started_at: "2026-12-14T19:00:00Z".into(),
    };
    write_session_discovery(tmp_dir.path(), &discovery, true).unwrap();

    let server_handle = thread::spawn(move || {
        let mut ws = accept_mock_ws(&listener, token);

        // 1. Receive session.hello
        let hello_req = match read_wire(&mut ws) {
            WireMessage::Request(r) => r,
            other => panic!("expected session.hello request, got {other:?}"),
        };
        assert_eq!(hello_req.method, methods::SESSION_HELLO);
        let hello: SessionHello = hello_req.parse_params().unwrap();
        assert_eq!(hello.tool_id, "lovelypic");
        assert_eq!(hello.framework, ToolFramework::Gpui022);
        assert_eq!(hello.session_id, "sess-gpui-1");

        // 2. Send session.welcome
        let welcome = SessionWelcome {
            protocol_version: PROTOCOL_VERSION,
            workstation_version: "0.1.0".into(),
            session_id: "sess-gpui-1".into(),
            case_id: Some("case-stego".into()),
            case_title: Some("Stego Challenge".into()),
            theme: ThemeId::Wuye,
            locale: "zh-CN".into(),
            mode: ModePreset::Practice,
            policy: ModePreset::Practice.default_policy(),
            server_time: "2026-12-14T19:00:01Z".into(),
            accepted_capabilities: vec!["evidence.open".into()],
        };
        write_wire(
            &mut ws,
            WireMessage::Response(RpcResponse::ok_payload(hello_req.id, &welcome).unwrap()),
        );

        // 3. Push inbound theme.sync, mode.sync, evidence.open, view.jump, case.closing
        write_wire(
            &mut ws,
            WireMessage::Notification(
                RpcNotification::from_payload(
                    methods::THEME_SYNC,
                    &ThemeSync {
                        theme: ThemeId::Molv,
                        locale: Some("en-US".into()),
                        source_tool: Some("workstation".into()),
                    },
                )
                .unwrap(),
            ),
        );
        write_wire(
            &mut ws,
            WireMessage::Notification(
                RpcNotification::from_payload(
                    methods::MODE_SYNC,
                    &ModeSync {
                        mode: ModePreset::Competition,
                        policy: ModePreset::Competition.default_policy(),
                        case_id: Some("case-stego".into()),
                    },
                )
                .unwrap(),
            ),
        );
        write_wire(
            &mut ws,
            WireMessage::Notification(
                RpcNotification::from_payload(
                    methods::EVIDENCE_OPEN,
                    &EvidenceOpen {
                        evidence_id: "ev-img".into(),
                        case_id: "case-stego".into(),
                        path: "C:\\chal\\hidden.png".into(),
                        kind: ArtifactKind::ImageFile,
                        sha256: Some("cafebabe".into()),
                        hash_scope: HashScope::FullFile,
                        read_only: true,
                        display_name: Some("hidden.png".into()),
                        locator: None,
                        extra: serde_json::Value::Null,
                    },
                )
                .unwrap(),
            ),
        );
        write_wire(
            &mut ws,
            WireMessage::Notification(
                RpcNotification::from_payload(
                    methods::VIEW_JUMP,
                    &ViewJump {
                        case_id: Some("case-stego".into()),
                        locator: JumpLocator::Pic {
                            file_path: Some("C:\\chal\\hidden.png".into()),
                            mode: Some("stego".into()),
                            inspector: Some("lsb".into()),
                            overlay: None,
                            chunk_index: None,
                        },
                        focus_window: true,
                        reason: None,
                    },
                )
                .unwrap(),
            ),
        );
        write_wire(
            &mut ws,
            WireMessage::Request(
                RpcRequest::from_payload(
                    77u64,
                    methods::CASE_CLOSING,
                    &CaseClosing {
                        case_id: "case-stego".into(),
                        session_id: "sess-gpui-1".into(),
                        reason: "exit".into(),
                        deadline_ms: 3000,
                        force: false,
                    },
                )
                .unwrap(),
            ),
        );

        // 4. Receive case.closing ack + all 8 outbound pushes.
        let ack_wire = read_wire(&mut ws);
        match ack_wire {
            WireMessage::Response(resp) => {
                assert_eq!(resp.id, Some(RpcId::Number(77)));
                let ack: CaseClosingAck = serde_json::from_value(resp.result.unwrap()).unwrap();
                assert!(ack.ready);
            }
            other => panic!("expected case.closing response, got {other:?}"),
        }

        let expected = [
            methods::FINDING_PUSH,
            methods::ARTIFACT_PUSH,
            methods::FLAG_PUSH,
            methods::IOC_PUSH,
            methods::TIMELINE_PUSH,
            methods::PIN_PUSH,
            methods::RELAY_REQUEST,
            methods::JOB_PROGRESS,
        ];
        for method in expected {
            let wire = read_wire(&mut ws);
            let actual = match wire {
                WireMessage::Notification(n) => n.method,
                WireMessage::Request(r) => r.method,
                other => panic!("unexpected outbound wire: {other:?}"),
            };
            assert_eq!(actual, method);
        }
    });

    let mut cfg = WorkstationConfig::new("lovelypic", "0.0.7")
        .with_tool_name("LovelyPic")
        .with_discovery_dir(tmp_dir.path().to_path_buf())
        .with_capabilities(vec!["evidence.open".into(), "view.jump".into()]);
    cfg.initial_backoff = Duration::from_millis(40);

    let (client, event_rx) = TransportClient::spawn(cfg);

    let mut seen_welcome = false;
    let mut seen_theme = false;
    let mut seen_mode = false;
    let mut seen_open = false;
    let mut seen_jump = false;
    let mut seen_closing = false;

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline
        && !(seen_welcome && seen_theme && seen_mode && seen_open && seen_jump && seen_closing)
    {
        match event_rx.try_recv() {
            Ok(WorkstationEvent::Welcome(w)) => {
                assert_eq!(w.case_id.as_deref(), Some("case-stego"));
                seen_welcome = true;
            }
            Ok(WorkstationEvent::ThemeSync(t)) => {
                assert_eq!(t.theme, ThemeId::Molv);
                seen_theme = true;
            }
            Ok(WorkstationEvent::ModeSync(m)) => {
                assert_eq!(m.mode, ModePreset::Competition);
                seen_mode = true;
            }
            Ok(WorkstationEvent::EvidenceOpen(o)) => {
                assert_eq!(o.evidence_id, "ev-img");
                seen_open = true;
            }
            Ok(WorkstationEvent::ViewJump(j)) => {
                assert!(matches!(j.locator, JumpLocator::Pic { .. }));
                seen_jump = true;
            }
            Ok(WorkstationEvent::CaseClosing(c)) => {
                assert_eq!(c.case_id, "case-stego");
                seen_closing = true;
            }
            Ok(WorkstationEvent::ConnectionChanged { .. }) => {}
            Err(_) => thread::sleep(Duration::from_millis(10)),
        }
    }

    assert!(seen_welcome && seen_theme && seen_mode && seen_open && seen_jump && seen_closing);
    assert!(client.is_connected());
    assert_eq!(client.current_case().as_deref(), Some("case-stego"));
    assert_eq!(client.status().theme, Some(ThemeId::Molv));

    client
        .ack_case_closing(CaseClosingAck {
            case_id: "case-stego".into(),
            tool_id: "lovelypic".into(),
            ready: true,
            has_unsaved_changes: false,
            active_jobs: 0,
            message: None,
        })
        .unwrap();

    client
        .push_finding(FindingPush {
            id: None,
            case_id: Some("case-stego".into()),
            source_tool: "lovelypic".into(),
            title: "LSB Flag".into(),
            summary: "Extracted from R0".into(),
            severity: Severity::Medium,
            category: Some("stego".into()),
            confidence: Some(0.99),
            mitre_ids: vec![],
            tags: vec!["lsb".into()],
            evidence_sha256: Some("cafebabe".into()),
            hash_scope: HashScope::FullFile,
            locator: None,
            observed_at: None,
            metadata: serde_json::Value::Null,
        })
        .unwrap();
    client
        .push_artifact(ArtifactPush {
            id: None,
            case_id: Some("case-stego".into()),
            source_tool: "lovelypic".into(),
            kind: ArtifactKind::Archive,
            label: "trailing.zip".into(),
            path: Some("C:\\out\\trailing.zip".into()),
            preview: None,
            sha256: Some("aabbcc".into()),
            hash_scope: HashScope::FullFile,
            byte_size: Some(256),
            mime_type: None,
            parent_evidence_id: None,
            locator: None,
            collected_at: None,
            metadata: serde_json::Value::Null,
        })
        .unwrap();
    client
        .push_flag(FlagPush {
            id: None,
            case_id: Some("case-stego".into()),
            source_tool: "lovelypic".into(),
            flag_value: "flag{gpui_stego_ok}".into(),
            question_id: None,
            confidence: Some(1.0),
            evidence_sha256: Some("cafebabe".into()),
            locator: None,
            note: None,
            discovered_at: None,
        })
        .unwrap();
    client
        .push_ioc(IocPush {
            id: None,
            case_id: Some("case-stego".into()),
            source_tool: "lovelypic".into(),
            kind: IocKind::Url,
            value: "https://example.invalid/drop".into(),
            severity: Severity::Low,
            confidence: None,
            verdict: None,
            mitre_id: None,
            tags: vec![],
            target_identity: None,
            locator: None,
            observed_at: None,
            metadata: serde_json::Value::Null,
        })
        .unwrap();
    client
        .push_timeline(TimelinePush {
            id: None,
            case_id: Some("case-stego".into()),
            source_tool: "lovelypic".into(),
            timestamp: "2026-12-14T18:45:00Z".into(),
            timestamp_precision: None,
            event_type: "exif_modify".into(),
            title: "Photoshop edit timestamp".into(),
            detail: None,
            target_identity: None,
            evidence_id: None,
            ioc_id: None,
            operation_id: None,
            locator: None,
            metadata: serde_json::Value::Null,
        })
        .unwrap();
    client
        .push_pin(PinPush {
            id: None,
            case_id: Some("case-stego".into()),
            source_tool: "lovelypic".into(),
            title: "Trailing ZIP after IEND".into(),
            note: "Send to Lovelycat".into(),
            color: None,
            tags: vec![],
            locator: None,
            created_at: None,
        })
        .unwrap();
    client
        .request_relay(RelayRequest {
            request_id: "rel-pic-cat".into(),
            from_tool: "lovelypic".into(),
            target_tool: "lovelycat".into(),
            action: "open_protected".into(),
            evidence_path: Some("C:\\out\\trailing.zip".into()),
            evidence_sha256: Some("aabbcc".into()),
            locator: None,
            payload: json!({}),
        })
        .unwrap();
    client
        .report_progress(JobProgress {
            job_id: "scan-1".into(),
            source_tool: "lovelypic".into(),
            case_id: Some("case-stego".into()),
            title: "Deep LSB scan".into(),
            stage: Some("zsteg".into()),
            status: JobStatus::Succeeded,
            progress: Some(1.0),
            current: Some(8),
            total: Some(8),
            message: None,
            cancellable: false,
            updated_at: None,
        })
        .unwrap();

    server_handle.join().expect("mock server thread succeeded");
    client.disconnect().unwrap();
    client.shutdown();
}

#[test]
fn gpui_transport_reconnects_after_transient_drop() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let token = "tok-gpui-reconn";

    let discovery = SessionDiscovery {
        protocol_version: PROTOCOL_VERSION,
        session_id: "sess-gpui-reconn".into(),
        http_url: format!("http://{addr}"),
        ws_url: format!("ws://{addr}/ws"),
        token: token.into(),
        pid: 9002,
        case_id: None,
        started_at: "2026-12-14T19:00:00Z".into(),
    };

    let server_handle = thread::spawn(move || {
        // First connection: read hello and close immediately.
        {
            let mut ws1 = accept_mock_ws(&listener, token);
            let msg1 = read_wire(&mut ws1);
            assert!(matches!(msg1, WireMessage::Request(r) if r.method == methods::SESSION_HELLO));
            let _ = ws1.close(None);
        }
        // Second connection: verify reconnect & second hello.
        let mut ws2 = accept_mock_ws(&listener, token);
        let msg2 = read_wire(&mut ws2);
        assert!(matches!(msg2, WireMessage::Request(r) if r.method == methods::SESSION_HELLO));
    });

    let mut cfg = WorkstationConfig::new("lovelycat", "0.0.2").with_discovery(discovery);
    cfg.initial_backoff = Duration::from_millis(40);
    cfg.max_backoff = Duration::from_millis(100);

    let (client, _rx) = TransportClient::spawn(cfg);
    server_handle.join().expect("reconnect server succeeded");
    client.shutdown();
}

#[test]
fn gpui_transport_dataset_rpc_and_clear_override() {
    let listener_a = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_a = listener_a.local_addr().unwrap();
    let token_a = "tok-gpui-ds-a";

    let listener_b = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_b = listener_b.local_addr().unwrap();
    let token_b = "tok-gpui-ds-b";

    let tmp_dir = tempfile::tempdir().unwrap();
    let disc_a = SessionDiscovery {
        protocol_version: PROTOCOL_VERSION,
        session_id: "sess-gpui-a".into(),
        http_url: format!("http://{addr_a}"),
        ws_url: format!("ws://{addr_a}/ws"),
        token: token_a.into(),
        pid: 9101,
        case_id: Some("case-a".into()),
        started_at: "2026-12-14T19:00:00Z".into(),
    };
    write_session_discovery(tmp_dir.path(), &disc_a, true).unwrap();

    let server_a = thread::spawn(move || {
        let mut ws = accept_mock_ws(&listener_a, token_a);
        let hello_req = match read_wire(&mut ws) {
            WireMessage::Request(r) => r,
            other => panic!("expected session.hello, got {other:?}"),
        };
        let hello: SessionHello = hello_req.parse_params().unwrap();
        assert_eq!(hello.session_id, "sess-gpui-a");

        // Send dataset.catalog request and assert correlated response.
        let cat_req = DatasetCatalogRequest {
            evidence_path: "C:\\img\\chal.png".into(),
            cache_dir: None,
            include_empty: false,
        };
        write_wire(
            &mut ws,
            WireMessage::Request(
                RpcRequest::from_payload(301u64, METHOD_DATASET_CATALOG, &cat_req).unwrap(),
            ),
        );
        match read_wire(&mut ws) {
            WireMessage::Response(resp) => {
                assert_eq!(resp.id, Some(RpcId::Number(301)));
                let parsed: DatasetCatalogResponse =
                    serde_json::from_value(resp.result.unwrap()).unwrap();
                assert_eq!(parsed.tool_id, "lovelypic");
                assert_eq!(parsed.modules.len(), 1);
            }
            other => panic!("expected DatasetCatalogResponse, got {other:?}"),
        }
    });

    let mut cfg = WorkstationConfig::new("lovelypic", "0.1.0")
        .with_discovery_dir(tmp_dir.path().to_path_buf())
        .with_session_id(Some("sess-gpui-a".into()))
        .with_dataset_handler(|method, params| match method.as_str() {
            METHOD_DATASET_CATALOG => {
                let req: DatasetCatalogRequest = serde_json::from_value(params)
                    .map_err(|e| (error_codes::INVALID_PARAMS, e.to_string()))?;
                let resp = DatasetCatalogResponse {
                    tool_id: "lovelypic".into(),
                    evidence_path: req.evidence_path,
                    db_path: None,
                    analysis_version: Some("1.0".into()),
                    modules: vec![DatasetModuleInfo {
                        id: "stego".into(),
                        title: "Stego".into(),
                        group: "image".into(),
                        row_count: 2,
                        severity: Some(Severity::Medium),
                        summary: None,
                        render_hint: DatasetRenderHint::Gallery,
                        columns: vec![DatasetColumn {
                            key: "method".into(),
                            label: "Method".into(),
                            width_hint: None,
                            mono: false,
                            severity_column: false,
                            badge: true,
                        }],
                        supports_gui_jump: true,
                        heavy_gui_only: false,
                    }],
                    total_records: 2,
                    cached: false,
                };
                serde_json::to_value(resp).map_err(|e| (error_codes::INTERNAL_ERROR, e.to_string()))
            }
            _ => Err((error_codes::METHOD_NOT_FOUND, "unsupported".into())),
        });
    cfg.initial_backoff = Duration::from_millis(40);

    let (client, _rx) = TransportClient::spawn(cfg);
    server_a.join().expect("server A dataset RPC succeeded");

    // Switch current.json to sess-gpui-b and invoke connect_session(None) to clear pin.
    let disc_b = SessionDiscovery {
        protocol_version: PROTOCOL_VERSION,
        session_id: "sess-gpui-b".into(),
        http_url: format!("http://{addr_b}"),
        ws_url: format!("ws://{addr_b}/ws"),
        token: token_b.into(),
        pid: 9102,
        case_id: Some("case-b".into()),
        started_at: "2026-12-14T19:01:00Z".into(),
    };
    write_session_discovery(tmp_dir.path(), &disc_b, true).unwrap();

    let server_b = thread::spawn(move || {
        let mut ws = accept_mock_ws(&listener_b, token_b);
        let hello_req = match read_wire(&mut ws) {
            WireMessage::Request(r) => r,
            other => panic!("expected session.hello on B, got {other:?}"),
        };
        let hello: SessionHello = hello_req.parse_params().unwrap();
        assert_eq!(hello.session_id, "sess-gpui-b");
    });

    client.connect_session(None).unwrap();
    server_b
        .join()
        .expect("server B reconnect after clearing session pin succeeded");
    client.shutdown();
}
