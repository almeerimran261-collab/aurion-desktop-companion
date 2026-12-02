use contracts::{ActionResult, AssistantEvent, AssistantState, Intent};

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
