#![cfg(not(feature = "workstation"))]

use lovely_ws_gpui::{WorkstationConfig, WorkstationGlobal, init_with_config};
use lovely_ws_proto::FlagPush;

#[test]
fn noop_feature_disabled_compiles_and_is_safe() {
    let mut fake_cx = ();
    let cfg = WorkstationConfig::new("lovelypic", "0.0.7");
    let mut hub = init_with_config(&mut fake_cx, cfg);
    assert!(!hub.is_connected());
    assert_eq!(hub.current_case(), None);
    assert!(hub.connect().is_ok());
    assert!(
        hub.push_flag(FlagPush {
            id: None,
            case_id: None,
            source_tool: "lovelypic".into(),
            flag_value: "flag{noop}".into(),
            question_id: None,
            confidence: None,
            evidence_sha256: None,
            locator: None,
            note: None,
            discovered_at: None,
        })
        .is_ok()
    );
    assert!(hub.disconnect().is_ok());
    WorkstationGlobal::shutdown(&mut fake_cx);
}
