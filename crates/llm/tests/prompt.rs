use llm::{request_body, Exchange, LlmRequest, MAX_SENTENCE_CHARS, MODEL};

#[test]
fn body_is_strict_and_carries_only_what_the_spec_allows() {
    let request = LlmRequest {
        sentence: "é".repeat(1500),
        history: (0..8)
            .map(|i| Exchange {
                user: format!("u{i}"),
                reply: format!("r{i}"),
                outcome: "shown",
            })
            .collect(),
        app_names: vec!["notepad".into()],
        site_names: vec!["github".into()],
    };
    let body = request_body(&request);
    assert_eq!(body["model"], MODEL);
    assert_eq!(body["response_format"]["type"], "json_schema");
    assert_eq!(body["response_format"]["json_schema"]["strict"], true);
    let schema = &body["response_format"]["json_schema"]["schema"];
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["required"], serde_json::json!(["kind", "value"]));
    assert!(body.get("tools").is_none() && body.get("stream").is_none());
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1 + 6 * 2 + 1); // system, last 6 pairs, sentence
    assert_eq!(messages[1]["content"], "u2");
    assert_eq!(messages[2]["content"], "r2\n[outcome: shown]");
    assert_eq!(
        messages.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        MAX_SENTENCE_CHARS
    );
    let system = messages[0]["content"].as_str().unwrap();
    assert!(system.contains("notepad") && system.contains("github"));
}

#[test]
fn instructions_allow_any_app_and_no_longer_promise_a_question() {
    let request = LlmRequest {
        sentence: "open spotify".into(),
        history: vec![],
        app_names: vec!["notepad".into()],
        site_names: vec![],
    };
    let body = request_body(&request);
    let system = body["messages"][0]["content"].as_str().unwrap();
    assert!(
        system.contains("any app on this PC, named as the user said it"),
        "{system}"
    );
    assert!(!system.contains("asks the user before"), "{system}");
    assert!(
        system.contains("may ask the user first for system tools and installers"),
        "{system}"
    );
}

#[test]
fn body_sets_model_limits_roles_and_the_reply_kinds() {
    let request = LlmRequest {
        sentence: "hello".into(),
        history: vec![Exchange {
            user: "x".repeat(1500),
            reply: "r".into(),
            outcome: "declined",
        }],
        app_names: vec![],
        site_names: vec![],
    };
    let body = request_body(&request);
    assert_eq!(MODEL, "openai/gpt-oss-120b");
    assert_eq!(body["max_completion_tokens"], 2048);
    assert_eq!(body["reasoning_effort"], "low");
    assert_eq!(body["include_reasoning"], false);

    let schema = &body["response_format"]["json_schema"]["schema"];
    assert_eq!(
        schema["properties"]["kind"]["enum"],
        serde_json::json!([
            "answer",
            "open_app",
            "open_site",
            "open_folder",
            "open_file"
        ])
    );
    assert_eq!(schema["properties"]["value"]["type"], "string");

    let messages = body["messages"].as_array().unwrap();
    let roles: Vec<_> = messages
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["system", "user", "assistant", "user"]);
    assert_eq!(
        messages[1]["content"].as_str().unwrap().len(),
        MAX_SENTENCE_CHARS
    );
    assert_eq!(messages[3]["content"], "hello");
}
