use llm::{
    parse_reply, LlmError, ReplyKind, MAX_ANSWER_CHARS, MAX_HISTORY_VALUE_CHARS, MAX_VALUE_CHARS,
};

#[test]
fn parses_each_kind() {
    for (name, kind) in [
        ("answer", ReplyKind::Answer),
        ("open_app", ReplyKind::OpenApp),
        ("open_site", ReplyKind::OpenSite),
        ("open_folder", ReplyKind::OpenFolder),
        ("open_file", ReplyKind::OpenFile),
    ] {
        let content = format!(r#"{{"kind":"{name}","value":"x"}}"#);
        let reply = parse_reply(&content).unwrap();
        assert_eq!((reply.kind, reply.value.as_str()), (kind, "x"));
        assert_eq!(reply.history_text(), content);
    }
}

#[test]
fn rejects_anything_else() {
    for bad in [
        "",
        "hello",
        "{}",
        r#"{"kind":"run","value":"x"}"#,
        r#"{"kind":"answer"}"#,
        r#"{"kind":"answer","value":"x","extra":1}"#,
        r#"{"kind":"answer","value":""}"#,
        r#"{"kind":"answer","value":"  \n "}"#,
        r#"{"kind":"open_app","value":" "}"#,
        // Shapes serde would otherwise accept for a derived struct or enum.
        r#"["answer","x"]"#,
        r#"{"kind":{"answer":null},"value":"x"}"#,
    ] {
        assert_eq!(parse_reply(bad).unwrap_err(), LlmError::BadReply, "{bad}");
    }
}

#[test]
fn long_answers_are_cut_and_long_action_values_refused() {
    let long = "a".repeat(3000);
    let answer = parse_reply(&format!(r#"{{"kind":"answer","value":"{long}"}}"#)).unwrap();
    assert_eq!(answer.value.chars().count(), MAX_ANSWER_CHARS);
    assert!(parse_reply(&format!(r#"{{"kind":"open_site","value":"{long}"}}"#)).is_err());
}

#[test]
fn limits_count_characters_not_bytes() {
    let at_limit = "é".repeat(MAX_VALUE_CHARS);
    let reply = parse_reply(&format!(r#"{{"kind":"open_file","value":"{at_limit}"}}"#)).unwrap();
    assert_eq!(reply.value, at_limit);

    let long = "é".repeat(MAX_ANSWER_CHARS + 1);
    let answer = parse_reply(&format!(r#"{{"kind":"answer","value":"{long}"}}"#)).unwrap();
    assert_eq!(answer.value.chars().count(), MAX_ANSWER_CHARS);
}

#[test]
fn an_answer_that_is_blank_after_cutting_is_refused() {
    let content = format!(
        r#"{{"kind":"answer","value":"{}x"}}"#,
        " ".repeat(MAX_ANSWER_CHARS)
    );
    assert_eq!(parse_reply(&content), Err(LlmError::BadReply));
}

#[test]
fn error_messages_are_exact() {
    for (error, message) in [
        (
            LlmError::Offline,
            "I couldn't reach Groq. Check your internet connection.",
        ),
        (
            LlmError::BadKey,
            "Groq rejected the API key. Check it in Settings.",
        ),
        (
            LlmError::RateLimited,
            "Groq's rate limit was reached. Try again later.",
        ),
        (
            LlmError::Server(503),
            "Groq had a problem (error 503). Try again later.",
        ),
        (LlmError::Timeout, "Groq took too long to answer."),
        (LlmError::BadReply, "Groq sent a reply I couldn't use."),
        (
            LlmError::TooLarge,
            "That was too much for Groq. Press Clear chat and try again.",
        ),
        (
            LlmError::KeyUnreadable,
            "I couldn't read your API key. Save it again in Settings.",
        ),
    ] {
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn the_history_keeps_kind_and_a_cut_value_as_valid_json() {
    // The model's own spacing is not kept, and the value is cut by characters.
    let long = "\u{e9}".repeat(MAX_ANSWER_CHARS);
    let reply = parse_reply(&format!(r#"{{ "kind" : "answer", "value" : "{long}" }}"#)).unwrap();

    let text = reply.history_text();

    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json.as_object().unwrap().len(), 2);
    assert_eq!(json["kind"], "answer");
    let value = json["value"].as_str().unwrap();
    assert_eq!(MAX_HISTORY_VALUE_CHARS, 1000);
    assert_eq!(value.chars().count(), MAX_HISTORY_VALUE_CHARS);
    assert!(long.starts_with(value));

    // Quotes and backslashes stay valid JSON.
    let odd = parse_reply(r#"{"kind":"open_file","value":"Documents\\\"a\".txt"}"#).unwrap();
    assert_eq!(parse_reply(&odd.history_text()), Ok(odd));
}
