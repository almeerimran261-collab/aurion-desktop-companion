use contracts::{ActionResult, AssistantEvent, AssistantState, Confirmation, Intent};

fn roundtrip<T>(value: &T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned,
{
    let json = serde_json::to_string(value).expect("serialize");
    serde_json::from_str(&json).expect("deserialize")
}

#[test]
fn intent_roundtrips_through_json() {
    let intent = Intent::OpenApp {
        name: "notepad".into(),
    };
    assert_eq!(roundtrip(&intent), intent);
}

#[test]
fn failed_action_result_roundtrips_through_json() {
    let result = ActionResult::Failed {
        reason: "not found".into(),
    };
    assert_eq!(roundtrip(&result), result);
}

#[test]
fn enums_serialize_with_a_type_tag() {
    let json = serde_json::to_string(&Intent::OpenApp {
        name: "notepad".into(),
    })
    .unwrap();
    assert_eq!(json, r#"{"type":"OpenApp","name":"notepad"}"#);
}

#[test]
fn event_roundtrips_through_json() {
    let event = AssistantEvent::StateChanged {
        state: AssistantState::Processing,
    };
    assert_eq!(roundtrip(&event), event);
}

#[test]
fn cloud_variants_roundtrip_through_json() {
    let answer = ActionResult::Answer {
        text: "Paris.".into(),
    };
    assert_eq!(roundtrip(&answer), answer);
    let pending = ActionResult::NeedsConfirmation;
    assert_eq!(roundtrip(&pending), pending);
    let event = AssistantEvent::ConfirmRequested {
        confirmation: Confirmation {
            id: 7,
            question: "Open this site?".into(),
            detail: "https://docs.rs".into(),
        },
    };
    assert_eq!(roundtrip(&event), event);
    let state = AssistantState::Confirming;
    assert_eq!(roundtrip(&state), state);
}

#[test]
fn settings_default_has_cloud_off() {
    assert!(!contracts::UserSettings::default().cloud_enabled);
}

#[test]
fn settings_default_uses_default_shortcut() {
    let s = contracts::UserSettings::default();
    assert_eq!(s.shortcut, contracts::DEFAULT_SHORTCUT);
    assert_eq!(contracts::DEFAULT_SHORTCUT, "Ctrl+Alt+A");
    assert!(s.apps.is_empty() && s.sites.is_empty());
}

#[test]
fn settings_default_has_new_voice_fields() {
    let s = contracts::UserSettings::default();
    assert_eq!(contracts::DEFAULT_PUSH_TO_TALK, "Ctrl+Alt+V");
    assert_eq!(s.push_to_talk, "Ctrl+Alt+V");
    assert!(s.speak_replies);
    assert!(!s.start_with_windows);
}

#[test]
fn old_settings_file_without_voice_fields_still_loads() {
    let s: contracts::UserSettings =
        serde_json::from_str(r#"{"shortcut":"Ctrl+Shift+K"}"#).unwrap();
    assert_eq!(s.shortcut, "Ctrl+Shift+K");
    assert_eq!(s.push_to_talk, contracts::DEFAULT_PUSH_TO_TALK);
    assert!(s.speak_replies);
    assert!(!s.start_with_windows);
}

#[test]
fn settings_round_trips_through_json() {
    let s = contracts::UserSettings {
        shortcut: "Ctrl+Shift+K".into(),
        apps: vec![contracts::AppEntry {
            name: "calc".into(),
            path: "C:\\x\\calc.exe".into(),
        }],
        sites: vec![contracts::SiteEntry {
            name: "docs".into(),
            url: "https://docs.rs".into(),
        }],
        push_to_talk: "Ctrl+Shift+V".into(),
        speak_replies: false,
        start_with_windows: true,
        cloud_enabled: true,
    };
    let json = serde_json::to_string(&s).unwrap();
    assert!(
        json.contains("\"shortcut\"") && json.contains("\"apps\"") && json.contains("\"sites\"")
    );
    assert_eq!(roundtrip(&s), s);
}

#[test]
fn partial_json_fills_missing_fields() {
    let s: contracts::UserSettings = serde_json::from_str(r#"{"apps":[]}"#).unwrap();
    assert_eq!(s.shortcut, contracts::DEFAULT_SHORTCUT);
    assert!(s.sites.is_empty());
}
