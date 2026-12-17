use lovely_ws_proto::*;
use serde_json::json;

#[test]
fn theme_ids_match_fifteen_canonical_ecosystem_themes_verbatim() {
    assert_eq!(ThemeId::LIGHT_ALL.len(), 10);
    assert_eq!(ThemeId::DARK_ALL.len(), 5);
    assert_eq!(ThemeId::ALL.len(), 15);

    let expected_light = [
        (ThemeId::Light, "light", "月白", "Moon White"),
        (ThemeId::Pink, "pink", "桃夭", "Peach Blossom"),
        (ThemeId::Tingwu, "tingwu", "庭芜绿", "Court Green"),
        (ThemeId::Dongfang, "dongfang", "东方既白", "Daybreak Blue"),
        (ThemeId::Chunchen, "chunchen", "春辰", "Spring Olive"),
        (ThemeId::Ruolan, "ruolan", "挼蓝", "Soft Indigo"),
        (ThemeId::Linye, "linye", "林野脉冲", "Forest Pulse"),
        (ThemeId::Shanhu, "shanhu", "珊瑚警报", "Coral Alert"),
        (ThemeId::Nihong, "nihong", "霓虹频谱", "Neon Spectrum"),
        (ThemeId::Spark, "spark", "小小火花", "Little Spark"),
    ];
    for (idx, (theme, id, zh, en)) in expected_light.iter().enumerate() {
        assert_eq!(ThemeId::LIGHT_ALL[idx], *theme);
        assert!(!theme.is_dark());
        assert_eq!(theme.id(), *id);
        assert_eq!(theme.label_zh(), *zh);
        assert_eq!(theme.label_en(), *en);
        assert_eq!(ThemeId::from_id(id), Some(*theme));
        assert_eq!(theme.to_string(), *id);
        assert_eq!(id.parse::<ThemeId>().unwrap(), *theme);
        let serialized = serde_json::to_string(theme).unwrap();
        assert_eq!(serialized, format!("\"{id}\""));
        let decoded: ThemeId = serde_json::from_str(&serialized).unwrap();
        assert_eq!(decoded, *theme);
    }

    let expected_dark = [
        (ThemeId::Dark, "dark", "玄青", "Ink Blue"),
        (ThemeId::Shenhai, "shenhai", "深海薄荷绿", "Deep Sea Mint"),
        (ThemeId::Wuye, "wuye", "午夜蓝紫", "Midnight Violet"),
        (ThemeId::Jiaotang, "jiaotang", "咖棕焦糖", "Caramel Mocha"),
        (ThemeId::Molv, "molv", "墨绿玫瑰", "Ink Green Rose"),
    ];
    for (idx, (theme, id, zh, en)) in expected_dark.iter().enumerate() {
        assert_eq!(ThemeId::DARK_ALL[idx], *theme);
        assert!(theme.is_dark());
        assert_eq!(theme.id(), *id);
        assert_eq!(theme.label_zh(), *zh);
        assert_eq!(theme.label_en(), *en);
        assert_eq!(ThemeId::from_id(id), Some(*theme));
        let serialized = serde_json::to_string(theme).unwrap();
        assert_eq!(serialized, format!("\"{id}\""));
        let decoded: ThemeId = serde_json::from_str(&serialized).unwrap();
        assert_eq!(decoded, *theme);
    }

    for theme in ThemeId::ALL {
        for swatch in theme.swatches() {
            assert_eq!(swatch.len(), 7, "swatch {swatch} must be #rrggbb");
            assert!(swatch.starts_with('#'));
            assert!(swatch[1..].bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }

    assert_eq!(ThemeId::from_id("unknown-theme"), None);
    assert_eq!(ThemeId::resolve_or_default("unknown-theme"), ThemeId::Light);
}

#[test]
fn mode_preset_policies_and_domain_enums_roundtrip() {
    let forensic = ModePreset::Forensic.default_policy();
    assert!(forensic.read_only_evidence);
    assert!(forensic.require_sha256);
    assert!(forensic.strict_audit_journal);
    assert!(!forensic.timer_enabled);
    assert!(!forensic.hints_locked);
    assert!(!forensic.walkthrough_locked);

    let comp = ModePreset::Competition.default_policy();
    assert!(comp.timer_enabled);
    assert!(comp.hints_locked);
    assert!(comp.walkthrough_locked);
    assert!(comp.compact_layout);

    assert!(Severity::Info < Severity::Low);
    assert!(Severity::Low < Severity::Medium);
    assert!(Severity::Medium < Severity::High);
    assert!(Severity::High < Severity::Critical);

    let ioc_kinds = [
        IocKind::Ip,
        IocKind::Domain,
        IocKind::Url,
        IocKind::Hash,
        IocKind::Path,
        IocKind::DroppedFile,
        IocKind::RegistryKey,
        IocKind::Mutex,
        IocKind::NamedPipe,
        IocKind::Process,
        IocKind::Command,
        IocKind::User,
        IocKind::Email,
        IocKind::Credential,
        IocKind::CryptoKey,
        IocKind::Other,
    ];
    for kind in ioc_kinds {
        let s = serde_json::to_string(&kind).unwrap();
        let back: IocKind = serde_json::from_str(&s).unwrap();
        assert_eq!(back, kind);
    }

    let locators = [
        JumpLocator::Carve {
            case_id: Some("case-1".into()),
            volume_id: Some("vol-0".into()),
            node_id: Some("42".into()),
            path: Some("/Users/alice/secret.png".into()),
            uri: Some("lovelycarve://open/case-1".into()),
            offset: Some(4096),
        },
        JumpLocator::Spark {
            file_path: Some("capture.pcap".into()),
            packet_no: Some(128),
            stream_id: Some("tcp-4".into()),
            panel_id: Some("http".into()),
            filter: Some("http.request".into()),
        },
        JumpLocator::Mem {
            image_path: Some("mem.raw".into()),
            pid: Some(1337),
            plugin: Some("windows.pslist".into()),
            address: Some("0xfffff800".into()),
            query: None,
        },
        JumpLocator::Pic {
            file_path: Some("chal.png".into()),
            mode: Some("stego".into()),
            inspector: Some("lsb".into()),
            overlay: Some("bitplane".into()),
            chunk_index: Some(2),
        },
        JumpLocator::Cat {
            protected_path: Some("locked.zip".into()),
            hash: Some("$pkzip$...".into()),
            hash_mode: Some(17220),
            image_path: None,
            job_id: Some("job-9".into()),
        },
        JumpLocator::Sandbox {
            run_id: Some("run-abc".into()),
            sample_sha256: Some("deadbeef".into()),
            section: Some("iocs".into()),
            pid: Some(444),
        },
        JumpLocator::Hawk {
            target_id: Some("srv-01".into()),
            case_id: Some("ir-01".into()),
            view: Some("timeline".into()),
            evidence_id: Some("ev-1".into()),
            ioc_id: None,
            operation_id: Some("op-7".into()),
        },
        JumpLocator::Generic {
            target: "custom-tool".into(),
            locator: Some("row:12".into()),
            extra: json!({"k": "v"}),
        },
    ];
    for locator in locators {
        let json_val = serde_json::to_value(&locator).unwrap();
        assert!(json_val.get("tool").and_then(|v| v.as_str()).is_some());
        let back: JumpLocator = serde_json::from_value(json_val).unwrap();
        assert_eq!(back, locator);
    }
}

#[test]
fn all_seventeen_bidirectional_rpc_payloads_roundtrip() {
    let hello = SessionHello {
        protocol_version: PROTOCOL_VERSION,
        tool_id: "lovelycarve".into(),
        tool_name: "LovelyCarve".into(),
        tool_version: "1.0.0".into(),
        framework: ToolFramework::Tauri2,
        pid: 4242,
        session_id: "sess_01".into(),
        capabilities: vec!["evidence.open".into(), "view.jump".into()],
        license_state: LicenseState::Active,
        instance_id: Some("inst-1".into()),
        data_dir: Some("C:\\tmp\\carve".into()),
    };
    let req = RpcRequest::from_payload(1u64, methods::SESSION_HELLO, &hello).unwrap();
    let frame = WireMessage::Request(req.clone()).encode_frame().unwrap();
    let decoded = WireMessage::decode_frame(frame.as_bytes()).unwrap();
    assert_eq!(decoded, WireMessage::Request(req.clone()));
    assert_eq!(req.parse_params::<SessionHello>().unwrap(), hello);

    let welcome = SessionWelcome {
        protocol_version: PROTOCOL_VERSION,
        workstation_version: "0.1.0".into(),
        session_id: "sess_01".into(),
        case_id: Some("case-42".into()),
        case_title: Some("Incident Alpha".into()),
        theme: ThemeId::Shenhai,
        locale: "zh-CN".into(),
        mode: ModePreset::Forensic,
        policy: ModePreset::Forensic.default_policy(),
        server_time: "2026-12-14T18:00:00Z".into(),
        accepted_capabilities: vec!["evidence.open".into()],
    };
    let resp = RpcResponse::ok_payload(1u64, &welcome).unwrap();
    let frame = WireMessage::Response(resp.clone()).encode_frame().unwrap();
    assert_eq!(
        WireMessage::decode_frame(frame.as_bytes()).unwrap(),
        WireMessage::Response(resp)
    );

    macro_rules! assert_roundtrip {
        ($method:expr, $ty:ty, $val:expr) => {{
            let val = $val;
            let notif = RpcNotification::from_payload($method, &val).unwrap();
            let raw = WireMessage::Notification(notif.clone())
                .encode_frame()
                .unwrap();
            let parsed = WireMessage::decode_frame(raw.as_bytes()).unwrap();
            match parsed {
                WireMessage::Notification(n) => {
                    assert_eq!(n.method, $method);
                    assert_eq!(n.parse_params::<$ty>().unwrap(), val);
                }
                other => panic!("expected notification, got {other:?}"),
            }
        }};
    }

    assert_roundtrip!(
        methods::THEME_SYNC,
        ThemeSync,
        ThemeSync {
            theme: ThemeId::Spark,
            locale: Some("zh-CN".into()),
            source_tool: Some("workstation".into()),
        }
    );
    assert_roundtrip!(
        methods::MODE_SYNC,
        ModeSync,
        ModeSync {
            mode: ModePreset::Competition,
            policy: ModePreset::Competition.default_policy(),
            case_id: Some("ctf-2026".into()),
        }
    );
    assert_roundtrip!(
        methods::EVIDENCE_OPEN,
        EvidenceOpen,
        EvidenceOpen {
            evidence_id: "ev-1".into(),
            case_id: "case-1".into(),
            path: "E:\\cases\\disk.e01".into(),
            kind: ArtifactKind::DiskImage,
            sha256: Some("abc123".into()),
            hash_scope: HashScope::FullFile,
            read_only: true,
            display_name: Some("disk.e01".into()),
            locator: None,
            extra: serde_json::Value::Null,
        }
    );
    assert_roundtrip!(
        methods::VIEW_JUMP,
        ViewJump,
        ViewJump {
            case_id: Some("case-1".into()),
            locator: JumpLocator::Spark {
                file_path: Some("net.pcap".into()),
                packet_no: Some(77),
                stream_id: None,
                panel_id: Some("dns".into()),
                filter: None,
            },
            focus_window: true,
            reason: Some("Inspect exfil DNS".into()),
        }
    );
    assert_roundtrip!(
        methods::CASE_CLOSING,
        CaseClosing,
        CaseClosing {
            case_id: "case-1".into(),
            session_id: "sess_01".into(),
            reason: "user_switch".into(),
            deadline_ms: 5000,
            force: false,
        }
    );
    assert_roundtrip!(
        methods::CASE_CLOSING_ACK,
        CaseClosingAck,
        CaseClosingAck {
            case_id: "case-1".into(),
            tool_id: "lovelyspark".into(),
            ready: true,
            has_unsaved_changes: false,
            active_jobs: 0,
            message: None,
        }
    );
    assert_roundtrip!(
        methods::FINDING_PUSH,
        FindingPush,
        FindingPush {
            id: Some("f-1".into()),
            case_id: Some("case-1".into()),
            source_tool: "lovelysandbox".into(),
            title: "Cobalt Strike Beacon".into(),
            summary: "Matched YARA rule".into(),
            severity: Severity::Critical,
            category: Some("malware".into()),
            confidence: Some(0.95),
            mitre_ids: vec!["T1071.001".into()],
            tags: vec!["c2".into()],
            evidence_sha256: Some("0123abcd".into()),
            hash_scope: HashScope::FullFile,
            locator: None,
            observed_at: Some("2026-12-14T18:05:00Z".into()),
            metadata: json!({"rule": "cs_beacon"}),
        }
    );
    assert_roundtrip!(
        methods::ARTIFACT_PUSH,
        ArtifactPush,
        ArtifactPush {
            id: Some("art-1".into()),
            case_id: Some("case-1".into()),
            source_tool: "lovelypic".into(),
            kind: ArtifactKind::ImageFile,
            label: "extracted.png".into(),
            path: Some("C:\\out\\extracted.png".into()),
            preview: None,
            sha256: Some("ff00aa".into()),
            hash_scope: HashScope::ExternalArtifact,
            byte_size: Some(1024),
            mime_type: Some("image/png".into()),
            parent_evidence_id: Some("ev-1".into()),
            locator: None,
            collected_at: Some("2026-12-14T18:06:00Z".into()),
            metadata: serde_json::Value::Null,
        }
    );
    assert_roundtrip!(
        methods::FLAG_PUSH,
        FlagPush,
        FlagPush {
            id: None,
            case_id: Some("ctf-1".into()),
            source_tool: "lovelypic".into(),
            flag_value: "flag{stego_lsb_ok}".into(),
            question_id: Some("q1".into()),
            confidence: Some(1.0),
            evidence_sha256: Some("112233".into()),
            locator: None,
            note: Some("Found in R0 LSB".into()),
            discovered_at: Some("2026-12-14T18:07:00Z".into()),
        }
    );
    assert_roundtrip!(
        methods::IOC_PUSH,
        IocPush,
        IocPush {
            id: Some("ioc-1".into()),
            case_id: Some("case-1".into()),
            source_tool: "lovelyhawk".into(),
            kind: IocKind::Ip,
            value: "198.51.100.7".into(),
            severity: Severity::High,
            confidence: Some(0.9),
            verdict: Some("malicious".into()),
            mitre_id: Some("T1071".into()),
            tags: vec!["egress".into()],
            target_identity: Some("linux-prod-01".into()),
            locator: None,
            observed_at: Some("2026-12-14T18:08:00Z".into()),
            metadata: serde_json::Value::Null,
        }
    );
    assert_roundtrip!(
        methods::TIMELINE_PUSH,
        TimelinePush,
        TimelinePush {
            id: Some("tl-1".into()),
            case_id: Some("case-1".into()),
            source_tool: "lovelymem".into(),
            timestamp: "2026-12-14T17:59:59Z".into(),
            timestamp_precision: Some("second".into()),
            event_type: "process_start".into(),
            title: "spoolsv.exe spawned cmd.exe".into(),
            detail: Some("PID 4012 -> 5520".into()),
            target_identity: Some("srv2008".into()),
            evidence_id: Some("ev-mem".into()),
            ioc_id: None,
            operation_id: None,
            locator: None,
            metadata: serde_json::Value::Null,
        }
    );
    assert_roundtrip!(
        methods::PIN_PUSH,
        PinPush,
        PinPush {
            id: Some("pin-1".into()),
            case_id: Some("case-1".into()),
            source_tool: "lovelyspark".into(),
            title: "Suspicious TLS JA3".into(),
            note: "Matches beacon profile".into(),
            color: Some("#ef4444".into()),
            tags: vec!["tls".into()],
            locator: None,
            created_at: Some("2026-12-14T18:09:00Z".into()),
        }
    );
    assert_roundtrip!(
        methods::RELAY_REQUEST,
        RelayRequest,
        RelayRequest {
            request_id: "rel-1".into(),
            from_tool: "lovelycarve".into(),
            target_tool: "lovelycat".into(),
            action: "open_protected".into(),
            evidence_path: Some("C:\\case\\secret.zip".into()),
            evidence_sha256: Some("abcdef".into()),
            locator: None,
            payload: json!({"mode": 17220}),
        }
    );
    assert_roundtrip!(
        methods::JOB_PROGRESS,
        JobProgress,
        JobProgress {
            job_id: "job-1".into(),
            source_tool: "lovelycat".into(),
            case_id: Some("case-1".into()),
            title: "Cracking ZIP hash".into(),
            stage: Some("dictionary".into()),
            status: JobStatus::Running,
            progress: Some(0.42),
            current: Some(420_000),
            total: Some(1_000_000),
            message: Some("120 kH/s".into()),
            cancellable: true,
            updated_at: Some("2026-12-14T18:10:00Z".into()),
        }
    );
    assert_roundtrip!(
        methods::STATUS_HEARTBEAT,
        StatusHeartbeat,
        StatusHeartbeat {
            tool_id: "lovelycat".into(),
            session_id: "sess_01".into(),
            pid: 9999,
            uptime_secs: 120,
            active_jobs: 1,
            license_state: LicenseState::Unknown,
            busy: true,
            timestamp: "2026-12-14T18:11:00Z".into(),
        }
    );
}

#[test]
fn wire_message_enforces_frame_limit_and_jsonrpc_2_0_rules() {
    assert_eq!(MAX_FRAME_BYTES, 8 * 1024 * 1024);

    // Oversized decode rejected before JSON parsing.
    let huge = vec![b' '; MAX_FRAME_BYTES + 1];
    assert!(matches!(
        WireMessage::decode_frame(&huge),
        Err(ProtocolError::FrameTooLarge { .. })
    ));

    // Oversized encode rejected.
    let big_string = "a".repeat(MAX_FRAME_BYTES);
    let oversized_notif =
        WireMessage::Notification(RpcNotification::new("big.test", json!({ "blob": big_string })));
    assert!(matches!(
        oversized_notif.encode_frame(),
        Err(ProtocolError::FrameTooLarge { .. })
    ));

    // Wrong jsonrpc version rejected.
    let bad_ver = br#"{"jsonrpc":"1.0","id":1,"method":"session.hello","params":{}}"#;
    assert!(matches!(
        WireMessage::decode_frame(bad_ver),
        Err(ProtocolError::InvalidJsonRpcVersion(_))
    ));

    // Ambiguous message with both method and result rejected.
    let hybrid = br#"{"jsonrpc":"2.0","id":1,"method":"x","result":{}}"#;
    assert!(matches!(
        WireMessage::decode_frame(hybrid),
        Err(ProtocolError::InvalidWireMessage(_))
    ));

    // Response with both result and error rejected.
    let both = br#"{"jsonrpc":"2.0","id":1,"result":{},"error":{"code":-1,"message":"bad"}}"#;
    assert!(matches!(
        WireMessage::decode_frame(both),
        Err(ProtocolError::InvalidWireMessage(_))
    ));

    // Valid error response decodes cleanly.
    let err_resp = RpcResponse::err(
        Some(RpcId::String("req-9".into())),
        RpcError::new(error_codes::UNAUTHORIZED, "bad token"),
    );
    let encoded = WireMessage::Response(err_resp.clone()).encode_frame().unwrap();
    assert_eq!(
        WireMessage::decode_frame(encoded.as_bytes()).unwrap(),
        WireMessage::Response(err_resp)
    );
}

#[test]
fn security_helpers_enforce_loopback_origin_and_constant_time_eq() {
    assert!(constant_time_eq(b"secret-token-123", b"secret-token-123"));
    assert!(constant_time_eq(b"", b""));
    assert!(!constant_time_eq(b"secret-token-123", b"secret-token-124"));
    assert!(!constant_time_eq(b"short", b"longer"));
    assert!(!constant_time_eq(b"longer", b"short"));

    // Loopback hosts
    for valid in ["127.0.0.1", "::1", "[::1]", "localhost", "LOCALHOST"] {
        assert!(validate_loopback_host(valid), "expected valid host: {valid}");
    }
    for invalid in [
        "",
        "0.0.0.0",
        "::",
        "127.0.0.2",
        "192.168.1.1",
        "10.0.0.1",
        "localhost.evil.com",
        "evil-localhost",
        "127.0.0.1:8080",
        "user@127.0.0.1",
        "0177.0.0.1",
        "2130706433",
        " 127.0.0.1",
    ] {
        assert!(
            !validate_loopback_host(invalid),
            "expected invalid host: {invalid}"
        );
    }

    // Loopback URLs
    for valid in [
        "http://127.0.0.1:45123",
        "http://127.0.0.1:45123/rpc",
        "ws://127.0.0.1:45123/ws",
        "ws://[::1]:45123/ws",
        "https://localhost:8443/api",
        "wss://localhost/ws",
    ] {
        assert!(
            validate_loopback_url(valid).is_ok(),
            "expected valid loopback URL: {valid}"
        );
    }
    for invalid in [
        "",
        "ftp://127.0.0.1:21",
        "file:///etc/passwd",
        "http://0.0.0.0:8080",
        "http://192.168.1.10:8080",
        "http://example.com:8080",
        "http://user:pass@127.0.0.1:8080",
        "http://127.0.0.1:0",
        "http://127.0.0.1:99999",
        "http://127.0.0.1:abc",
        "ws://127.0.0.1:45123\r\nEvil: 1",
    ] {
        assert!(
            validate_loopback_url(invalid).is_err(),
            "expected invalid loopback URL: {invalid}"
        );
    }

    // Origin validation
    assert!(validate_origin(None));
    for valid in [
        "http://127.0.0.1",
        "http://127.0.0.1:14311",
        "https://127.0.0.1:4443",
        "http://localhost:5173",
        "http://[::1]:45123",
        "https://tauri.localhost",
        "http://tauri.localhost",
        "tauri://localhost",
    ] {
        assert!(
            validate_origin(Some(valid)),
            "expected valid origin: {valid}"
        );
    }
    for invalid in [
        "",
        "null",
        "NULL",
        "file://",
        "file:///C:/index.html",
        "https://evil.com",
        "https://tauri.localhost.evil.com",
        "https://tauri.localhost:8080",
        "https://tauri.localhost/path",
        "tauri://localhost/path",
        "tauri://evil",
        "http://127.0.0.1:8080/path",
        "http://user@127.0.0.1:8080",
        "http://127.0.0.1:0",
        "http://192.168.1.2:8080",
    ] {
        assert!(
            !validate_origin(Some(invalid)),
            "expected invalid origin: {invalid}"
        );
    }

    // Session IDs
    assert!(validate_session_id("ws-2026_01-abc"));
    for bad in ["", "../escape", "a/b", "a\\b", "has space", "a.b"] {
        assert!(!validate_session_id(bad), "expected invalid session id: {bad}");
    }
    assert!(!validate_session_id(&"x".repeat(129)));
}

#[test]
fn discovery_file_write_read_resolve_and_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let bus_dir = discovery_bus_dir_from_base(dir.path());

    let s1 = SessionDiscovery {
        protocol_version: PROTOCOL_VERSION,
        session_id: "sess-alpha".into(),
        http_url: "http://127.0.0.1:49152".into(),
        ws_url: "ws://127.0.0.1:49152/ws".into(),
        token: "tok-alpha-0123456789".into(),
        pid: 1111,
        case_id: Some("case-01".into()),
        started_at: "2026-12-14T18:00:00Z".into(),
    };
    let s2 = SessionDiscovery {
        protocol_version: PROTOCOL_VERSION,
        session_id: "sess-beta".into(),
        http_url: "http://127.0.0.1:49153".into(),
        ws_url: "ws://127.0.0.1:49153/ws".into(),
        token: "tok-beta-9876543210".into(),
        pid: 2222,
        case_id: Some("case-02".into()),
        started_at: "2026-12-14T18:01:00Z".into(),
    };

    let p1 = write_session_discovery(&bus_dir, &s1, true).unwrap();
    assert!(p1.exists());
    assert_eq!(read_session_discovery_from_file(&p1).unwrap(), s1);
    assert_eq!(
        resolve_session_discovery(None, Some(&bus_dir)).unwrap(),
        Some(s1.clone())
    );

    // Second session becomes current.json.
    let p2 = write_session_discovery(&bus_dir, &s2, true).unwrap();
    assert!(p2.exists());
    assert_eq!(
        resolve_session_discovery(None, Some(&bus_dir)).unwrap(),
        Some(s2.clone())
    );
    assert_eq!(
        resolve_session_discovery(Some("sess-alpha"), Some(&bus_dir)).unwrap(),
        Some(s1.clone())
    );

    // Removing sess-alpha must NOT delete current.json pointing to sess-beta.
    remove_session_discovery(&bus_dir, "sess-alpha").unwrap();
    assert!(!p1.exists());
    assert!(current_session_file_path(&bus_dir).exists());
    assert_eq!(
        resolve_session_discovery(None, Some(&bus_dir)).unwrap(),
        Some(s2.clone())
    );

    // Removing sess-beta DOES clean up current.json.
    remove_session_discovery(&bus_dir, "sess-beta").unwrap();
    assert!(!p2.exists());
    assert!(!current_session_file_path(&bus_dir).exists());

    // Rejects invalid discovery records.
    let mut bad = s1.clone();
    bad.http_url = "http://evil.example.com:8080".into();
    assert!(matches!(
        write_session_discovery(&bus_dir, &bad, false),
        Err(ProtocolError::InvalidLoopbackUrl(_))
    ));

    let mut bad_id = s1;
    bad_id.session_id = "../escape".into();
    assert!(matches!(
        write_session_discovery(&bus_dir, &bad_id, false),
        Err(ProtocolError::InvalidSessionId(_))
    ));
}

#[test]
fn dataset_method_constants_and_render_hints_match_wire_contract() {
    assert_eq!(rpc::METHOD_DATASET_CATALOG, "dataset.catalog");
    assert_eq!(rpc::METHOD_DATASET_QUERY, "dataset.query");
    assert_eq!(rpc::METHOD_DATASET_DETAIL, "dataset.detail");
    assert_eq!(rpc::METHOD_DATASET_ARTIFACT, "dataset.artifact");
    assert_eq!(rpc::METHOD_DATASET_ANALYZE, "dataset.analyze");

    assert_eq!(METHOD_DATASET_CATALOG, methods::DATASET_CATALOG);
    assert_eq!(METHOD_DATASET_QUERY, methods::DATASET_QUERY);
    assert_eq!(METHOD_DATASET_DETAIL, methods::DATASET_DETAIL);
    assert_eq!(METHOD_DATASET_ARTIFACT, methods::DATASET_ARTIFACT);
    assert_eq!(METHOD_DATASET_ANALYZE, methods::DATASET_ANALYZE);

    assert!(is_dataset_method("dataset.catalog"));
    assert!(is_dataset_method("dataset.query"));
    assert!(is_dataset_method("dataset.detail"));
    assert!(is_dataset_method("dataset.artifact"));
    assert!(is_dataset_method("dataset.analyze"));
    assert!(!is_dataset_method("evidence.open"));
    assert!(!is_dataset_method("dataset.unknown"));

    let hints = [
        (DatasetRenderHint::Table, "\"table\""),
        (DatasetRenderHint::KeyValue, "\"key_value\""),
        (DatasetRenderHint::Tree, "\"tree\""),
        (DatasetRenderHint::Stream, "\"stream\""),
        (DatasetRenderHint::Gallery, "\"gallery\""),
    ];
    for (hint, expected_json) in hints {
        let raw = serde_json::to_string(&hint).unwrap();
        assert_eq!(raw, expected_json);
        let back: DatasetRenderHint = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, hint);
    }
    assert_eq!(DatasetRenderHint::default(), DatasetRenderHint::Table);
}

#[test]
fn all_dataset_rpc_requests_and_responses_roundtrip_and_default_cleanly() {
    use std::collections::BTreeMap;

    let col = DatasetColumn {
        key: "src_ip".into(),
        label: "Source IP".into(),
        width_hint: Some(140),
        mono: true,
        severity_column: false,
        badge: true,
    };
    let module = DatasetModuleInfo {
        id: "http_requests".into(),
        title: "HTTP Requests".into(),
        group: "network".into(),
        row_count: 42,
        severity: Some(Severity::High),
        summary: Some("42 HTTP requests parsed".into()),
        render_hint: DatasetRenderHint::Table,
        columns: vec![col.clone()],
        supports_gui_jump: true,
        heavy_gui_only: false,
    };

    // 1. dataset.catalog
    let catalog_req = DatasetCatalogRequest {
        evidence_path: "E:\\case\\capture.pcap".into(),
        cache_dir: Some("E:\\case\\.cache".into()),
        include_empty: true,
    };
    let rpc_req = RpcRequest::from_payload(101u64, METHOD_DATASET_CATALOG, &catalog_req).unwrap();
    let frame = WireMessage::Request(rpc_req).encode_frame().unwrap();
    match WireMessage::decode_frame(frame.as_bytes()).unwrap() {
        WireMessage::Request(r) => {
            assert_eq!(r.method, METHOD_DATASET_CATALOG);
            assert_eq!(r.parse_params::<DatasetCatalogRequest>().unwrap(), catalog_req);
        }
        other => panic!("expected request, got {other:?}"),
    }

    let catalog_resp = DatasetCatalogResponse {
        tool_id: "lovelyspark".into(),
        evidence_path: "E:\\case\\capture.pcap".into(),
        db_path: Some("E:\\case\\.cache\\capture.sqlite".into()),
        analysis_version: Some("2.1.0".into()),
        modules: vec![module],
        total_records: 42,
        cached: true,
    };
    let rpc_resp = RpcResponse::ok_payload(101u64, &catalog_resp).unwrap();
    let frame = WireMessage::Response(rpc_resp).encode_frame().unwrap();
    match WireMessage::decode_frame(frame.as_bytes()).unwrap() {
        WireMessage::Response(r) => {
            let decoded: DatasetCatalogResponse = serde_json::from_value(r.result.unwrap()).unwrap();
            assert_eq!(decoded, catalog_resp);
        }
        other => panic!("expected response, got {other:?}"),
    }

    // 2. dataset.query
    let query_req = DatasetQueryRequest {
        evidence_path: "E:\\case\\capture.pcap".into(),
        cache_dir: None,
        module_id: "http_requests".into(),
        search: Some("flag{".into()),
        severity_filter: Some(Severity::Medium),
        sort_by: Some("packet_no".into()),
        sort_desc: true,
        offset: 10,
        limit: 50,
    };
    let rpc_req = RpcRequest::from_payload(102u64, METHOD_DATASET_QUERY, &query_req).unwrap();
    let frame = WireMessage::Request(rpc_req).encode_frame().unwrap();
    match WireMessage::decode_frame(frame.as_bytes()).unwrap() {
        WireMessage::Request(r) => {
            assert_eq!(r.parse_params::<DatasetQueryRequest>().unwrap(), query_req);
        }
        other => panic!("expected request, got {other:?}"),
    }

    let mut cells = BTreeMap::new();
    cells.insert("src_ip".into(), "10.0.0.5".into());
    cells.insert("uri".into(), "/upload.php".into());
    let row = DatasetRow {
        row_id: "row-7".into(),
        title: "POST /upload.php".into(),
        summary: Some("Suspicious webshell upload".into()),
        severity: Some(Severity::Critical),
        cells,
        jump_locator: Some(JumpLocator::Spark {
            file_path: Some("E:\\case\\capture.pcap".into()),
            packet_no: Some(88),
            stream_id: Some("tcp-3".into()),
            panel_id: Some("http".into()),
            filter: None,
        }),
        artifact_id: Some("art-http-7".into()),
        flag_candidates: vec!["flag{dataset_ok}".into()],
        ioc_candidates: vec![
            (IocKind::Ip, "10.0.0.5".into()),
            (IocKind::Url, "http://10.0.0.9/upload.php".into()),
        ],
    };
    let query_resp = DatasetQueryResponse {
        module_id: "http_requests".into(),
        total: 1,
        offset: 0,
        limit: 50,
        columns: vec![col],
        rows: vec![row],
    };
    let rpc_resp = RpcResponse::ok_payload(102u64, &query_resp).unwrap();
    let frame = WireMessage::Response(rpc_resp).encode_frame().unwrap();
    match WireMessage::decode_frame(frame.as_bytes()).unwrap() {
        WireMessage::Response(r) => {
            let decoded: DatasetQueryResponse = serde_json::from_value(r.result.unwrap()).unwrap();
            assert_eq!(decoded, query_resp);
        }
        other => panic!("expected response, got {other:?}"),
    }

    // 3. dataset.detail
    let detail_req = DatasetDetailRequest {
        evidence_path: "E:\\case\\capture.pcap".into(),
        cache_dir: None,
        module_id: "http_requests".into(),
        row_id: "row-7".into(),
    };
    let rpc_req = RpcRequest::from_payload(103u64, METHOD_DATASET_DETAIL, &detail_req).unwrap();
    assert_eq!(
        rpc_req.parse_params::<DatasetDetailRequest>().unwrap(),
        detail_req
    );

    let detail_resp = DatasetDetailResponse {
        row_id: "row-7".into(),
        title: "POST /upload.php".into(),
        summary: Some("Multipart PHP payload".into()),
        severity: Some(Severity::Critical),
        sections: vec![DetailSection {
            title: "Headers".into(),
            entries: vec![
                ("Host".into(), "10.0.0.9".into()),
                ("Content-Type".into(), "multipart/form-data".into()),
            ],
        }],
        payload_text: Some("<?php system($_GET['c']); ?>".into()),
        payload_hex: Some("3c3f706870".into()),
        preview_image_path: None,
        raw_json: json!({ "status": 200, "bytes": 28 }),
        jump_locator: Some(JumpLocator::Spark {
            file_path: Some("E:\\case\\capture.pcap".into()),
            packet_no: Some(88),
            stream_id: Some("tcp-3".into()),
            panel_id: Some("http".into()),
            filter: None,
        }),
        extractable_artifacts: vec![ExtractableArtifactRef {
            artifact_id: "art-http-7".into(),
            filename: "shell.php".into(),
            size_bytes: Some(28),
            mime: Some("text/x-php".into()),
            suggested_relay_tool: Some("lovelysandbox".into()),
        }],
        suggested_actions: vec!["extract_artifact".into(), "open_in_spark".into()],
    };
    let rpc_resp = RpcResponse::ok_payload(103u64, &detail_resp).unwrap();
    let frame = WireMessage::Response(rpc_resp).encode_frame().unwrap();
    match WireMessage::decode_frame(frame.as_bytes()).unwrap() {
        WireMessage::Response(r) => {
            let decoded: DatasetDetailResponse = serde_json::from_value(r.result.unwrap()).unwrap();
            assert_eq!(decoded, detail_resp);
        }
        other => panic!("expected response, got {other:?}"),
    }

    // 4. dataset.artifact
    let artifact_req = DatasetArtifactRequest {
        evidence_path: "E:\\case\\capture.pcap".into(),
        cache_dir: None,
        artifact_id: "art-http-7".into(),
        export_dir: "E:\\case\\exports".into(),
    };
    let rpc_req = RpcRequest::from_payload(104u64, METHOD_DATASET_ARTIFACT, &artifact_req).unwrap();
    assert_eq!(
        rpc_req.parse_params::<DatasetArtifactRequest>().unwrap(),
        artifact_req
    );

    let artifact_resp = DatasetArtifactResponse {
        artifact_id: "art-http-7".into(),
        path: "E:\\case\\exports\\shell.php".into(),
        filename: "shell.php".into(),
        size_bytes: 28,
        sha256: "e3b0c44298fc1c149afbf4c8996fb924".into(),
        mime: Some("text/x-php".into()),
        suggested_relay_tool: Some("lovelysandbox".into()),
    };
    let rpc_resp = RpcResponse::ok_payload(104u64, &artifact_resp).unwrap();
    let frame = WireMessage::Response(rpc_resp).encode_frame().unwrap();
    match WireMessage::decode_frame(frame.as_bytes()).unwrap() {
        WireMessage::Response(r) => {
            let decoded: DatasetArtifactResponse =
                serde_json::from_value(r.result.unwrap()).unwrap();
            assert_eq!(decoded, artifact_resp);
        }
        other => panic!("expected response, got {other:?}"),
    }

    // 5. dataset.analyze
    let analyze_req = DatasetAnalyzeRequest {
        evidence_path: "E:\\case\\capture.pcap".into(),
        cache_dir: Some("E:\\case\\.cache".into()),
        force: true,
        decrypt: Some(DecryptHints {
            passwords: vec!["hunter2".into()],
            nt_hashes: vec!["31d6cfe0d16ae931b73c59d7e0c089c0".into()],
            wifi_passwords: vec!["corp-wifi:SecretPass".into()],
            tls_keylog_files: vec!["E:\\case\\sslkeylog.txt".into()],
            cs_beacon_keys_files: vec!["E:\\case\\beacon.keys".into()],
            kerberos_keys: vec!["E:\\case\\krb5.keytab".into()],
        }),
    };
    let rpc_req = RpcRequest::from_payload(105u64, METHOD_DATASET_ANALYZE, &analyze_req).unwrap();
    assert_eq!(
        rpc_req.parse_params::<DatasetAnalyzeRequest>().unwrap(),
        analyze_req
    );

    let analyze_resp = DatasetAnalyzeResponse {
        db_path: Some("E:\\case\\.cache\\capture.sqlite".into()),
        analysis_version: Some("2.1.0".into()),
        total_modules: 18,
        non_empty_modules: 9,
        total_records: 1420,
        findings_count: 6,
        flags_count: 2,
        iocs_count: 14,
        timeline_count: 35,
    };
    let rpc_resp = RpcResponse::ok_payload(105u64, &analyze_resp).unwrap();
    let frame = WireMessage::Response(rpc_resp).encode_frame().unwrap();
    match WireMessage::decode_frame(frame.as_bytes()).unwrap() {
        WireMessage::Response(r) => {
            let decoded: DatasetAnalyzeResponse = serde_json::from_value(r.result.unwrap()).unwrap();
            assert_eq!(decoded, analyze_resp);
        }
        other => panic!("expected response, got {other:?}"),
    }

    // 6. Minimal JSON deserialization checks #[serde(default)] across optional fields.
    let min_cat_req: DatasetCatalogRequest =
        serde_json::from_value(json!({ "evidence_path": "a.pcap" })).unwrap();
    assert_eq!(min_cat_req.cache_dir, None);
    assert!(!min_cat_req.include_empty);

    let min_query_req: DatasetQueryRequest =
        serde_json::from_value(json!({ "evidence_path": "a.pcap", "module_id": "dns" })).unwrap();
    assert_eq!(min_query_req.offset, 0);
    assert_eq!(min_query_req.limit, 0);
    assert!(!min_query_req.sort_desc);
    assert_eq!(min_query_req.severity_filter, None);

    let min_row: DatasetRow =
        serde_json::from_value(json!({ "row_id": "1", "title": "DNS Query" })).unwrap();
    assert!(min_row.cells.is_empty());
    assert!(min_row.flag_candidates.is_empty());
    assert!(min_row.ioc_candidates.is_empty());

    let min_detail: DatasetDetailResponse =
        serde_json::from_value(json!({ "row_id": "1", "title": "DNS Query" })).unwrap();
    assert_eq!(min_detail.raw_json, serde_json::Value::Null);
    assert!(min_detail.sections.is_empty());
    assert!(min_detail.extractable_artifacts.is_empty());

    let min_hints: DecryptHints = serde_json::from_value(json!({})).unwrap();
    assert_eq!(min_hints, DecryptHints::default());

    let min_analyze_resp: DatasetAnalyzeResponse = serde_json::from_value(json!({})).unwrap();
    assert_eq!(min_analyze_resp, DatasetAnalyzeResponse::default());
}
