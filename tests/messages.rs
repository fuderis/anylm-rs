use anylm::{Content, Message, Messages, Role, ToolCall, ToolCallFunction, Visibility};

fn tool_call(id: &str, name: &str, args: &str) -> ToolCall {
    ToolCall {
        id: id.to_string(),
        kind: "function".to_string(),
        func: ToolCallFunction {
            name: name.to_string(),
            json_str: args.to_string(),
        },
    }
}

#[test]
fn builders_accept_str_string_content_and_vec() {
    let msgs = Messages::new()
        .system("be brief")
        .user(String::from("hi"))
        .assistant(Content::text("hello"), vec![])
        .user(vec![Content::text("one"), Content::text("two")]);

    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs.messages[0].role, Role::System);
    assert_eq!(msgs.messages[3].content.len(), 2);
    assert!(msgs.tokens_count > 0);
}

#[test]
fn add_methods_work_through_a_mutable_reference() {
    fn fill(msgs: &mut Messages) {
        msgs.add_user("question");
        msgs.add_assistant("answer", vec![]);
    }

    let mut msgs = Messages::new();
    fill(&mut msgs);
    fill(&mut msgs);

    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs.last_assistant().unwrap().text(), "answer");
}

#[test]
fn tokens_count_is_the_sum_of_message_tokens() {
    let mut msgs = Messages::new().user("Hello, how are you doing today?");
    msgs.add_assistant("Fine, thanks!", vec![]);

    let sum: usize = msgs.messages.iter().map(|m| m.tokens_count).sum();
    assert_eq!(msgs.tokens_count, sum);
    assert_eq!(msgs.count_tokens(), sum);
}

#[test]
fn tool_calls_are_counted_in_tokens() {
    let plain = Message::assistant(vec![], vec![]);
    let with_calls = Message::assistant(vec![], vec![tool_call("1", "weather", "{\"location\":\"London\"}")]);

    assert!(with_calls.tokens_count > plain.tokens_count);
}

#[test]
fn push_str_creates_and_extends_the_assistant_message() {
    let mut msgs = Messages::new().user("hi");

    msgs.push_str(None, "Hel");
    msgs.push_str(None, "lo");
    msgs.push_str(None, "");

    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs.messages[1].role, Role::Assistant);
    assert_eq!(msgs.messages[1].text(), "Hello");
    // neighbouring text parts are glued together
    assert_eq!(msgs.messages[1].content.len(), 1);

    let sum: usize = msgs.messages.iter().map(|m| m.tokens_count).sum();
    assert_eq!(msgs.tokens_count, sum);
}

#[test]
fn push_str_after_tool_results_starts_a_new_assistant_message() {
    let mut msgs = Messages::new().user("weather?");
    msgs.add_assistant(Vec::<Content>::new(), vec![tool_call("c1", "weather", "{}")]);
    msgs.add_tool("c1", "sunny");

    msgs.push_str(None, "It's sunny.");

    // the answer must come AFTER the tool result, not be glued to the tool-calling message
    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs.messages[3].role, Role::Assistant);
    assert_eq!(msgs.messages[3].text(), "It's sunny.");
    assert!(msgs.messages[1].text().is_empty());
}

#[test]
fn push_str_into_a_tool_message_by_id() {
    let mut msgs = Messages::new().user("go");
    msgs.push_str(Some("call_1"), "part 1, ");
    msgs.push_str(Some("call_1"), "part 2");
    msgs.push_str(Some("call_2"), "other");

    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs.messages[1].tool_call_id, "call_1");
    assert_eq!(msgs.messages[1].text(), "part 1, part 2");
    assert_eq!(msgs.messages[2].tool_call_id, "call_2");
}

#[test]
fn slice_removes_pairs_from_start_and_end() {
    let build = || {
        Messages::new()
            .system("sys")
            .user("q1")
            .assistant("a1", vec![])
            .user("q2")
            .assistant("a2", vec![])
            .user("q3")
            .assistant("a3", vec![])
    };

    let mut msgs = build();
    let removed = msgs.slice(1);
    assert_eq!(removed.len(), 2);
    assert_eq!(removed[0].text(), "q1");
    assert_eq!(msgs.messages[0].role, Role::System);
    assert_eq!(msgs.messages[1].text(), "q2");

    let mut msgs = build();
    let removed = msgs.slice(-1);
    assert_eq!(removed.len(), 2);
    assert_eq!(removed[1].text(), "a3");
    assert_eq!(msgs.last().unwrap().text(), "a2");
}

#[test]
fn trim_to_tokens_drops_the_oldest_turns_but_keeps_system_and_last_turn() {
    let long = "word ".repeat(200);
    let mut msgs = Messages::new()
        .system("sys")
        .user(long.as_str())
        .assistant(long.as_str(), vec![])
        .user(long.as_str())
        .assistant(long.as_str(), vec![])
        .user("short question");

    let before = msgs.tokens_count;
    let removed = msgs.trim_to_tokens(before / 2).unwrap();

    assert!(!removed.is_empty());
    assert!(msgs.tokens_count <= before / 2);
    assert_eq!(msgs.messages[0].role, Role::System);
    assert_eq!(msgs.last().unwrap().text(), "short question");
    assert_eq!(msgs.tokens_count, msgs.messages.iter().map(|m| m.tokens_count).sum::<usize>());
}

#[test]
fn trim_to_tokens_reports_overflow_when_the_last_turn_does_not_fit() {
    let mut msgs = Messages::new().user("word ".repeat(300).as_str());
    let err = msgs.trim_to_tokens(10).unwrap_err();

    assert!(matches!(err, anylm::Error::ContextOverflowing));
    // nothing was lost
    assert_eq!(msgs.len(), 1);
}

#[test]
fn to_json_hides_debug_messages_and_visibility() {
    let mut msgs = Messages::new().user("visible");
    msgs.add_message(Message::user(vec!["secret".into()]).visibility(Visibility::Debug));
    msgs.add_message(Message::user(vec!["internal".into()]).visibility(Visibility::Internal));

    let json = msgs.to_json().unwrap();
    let arr = json.as_array().unwrap();

    assert_eq!(arr.len(), 2);
    assert!(arr.iter().all(|m| m.get("visibility").is_none()));
    assert_eq!(msgs.sendable().count(), 2);
}

#[test]
fn serde_roundtrip_recounts_tokens() {
    let msgs = Messages::new().user("hello there").assistant("general kenobi", vec![]);
    let json = serde_json::to_string(&msgs).unwrap();
    let back: Messages = serde_json::from_str(&json).unwrap();

    assert_eq!(back.messages, msgs.messages);
    assert_eq!(back.tokens_count, msgs.tokens_count);
}

fn temp_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("anylm-test-{}-{name}", std::process::id()))
}

#[tokio::test]
async fn save_and_read_roundtrip() {
    let path = temp_path("roundtrip.jsonl");
    let msgs = Messages::new()
        .user("hello")
        .assistant("hi", vec![tool_call("1", "t", "{}")]);

    msgs.save(&path).await.unwrap();
    let back = Messages::read(&path).await.unwrap();
    std::fs::remove_file(&path).ok();

    assert_eq!(back.messages, msgs.messages);
    assert_eq!(back.tokens_count, msgs.tokens_count);
}

#[tokio::test]
async fn save_last_appends_only_new_messages() {
    let path = temp_path("append.jsonl");
    std::fs::remove_file(&path).ok();

    let mut msgs = Messages::new().user("one");
    msgs.save_last(&path).await.unwrap();
    msgs.add_assistant("two", vec![]);
    msgs.save_last(&path).await.unwrap();
    msgs.add_user("three");
    msgs.add_assistant("four", vec![]);
    msgs.save_last_n(&path, 2).await.unwrap();

    let back = Messages::read(&path).await.unwrap();
    std::fs::remove_file(&path).ok();

    let texts: Vec<String> = back.iter().map(|m| m.text()).collect();
    assert_eq!(texts, ["one", "two", "three", "four"]);
}

#[tokio::test]
async fn read_reports_the_broken_line() {
    let path = temp_path("broken.jsonl");
    let good = serde_json::to_string(&Message::from("ok")).unwrap();
    std::fs::write(&path, format!("{good}\n{{not json}}\n")).unwrap();

    let err = Messages::read(&path).await.unwrap_err();
    std::fs::remove_file(&path).ok();

    match err {
        anylm::Error::InvalidMessagesFile { line, .. } => assert_eq!(line, 2),
        other => panic!("unexpected error: {other}"),
    }
}

#[tokio::test]
async fn read_missing_file_is_an_io_error() {
    let err = Messages::read(temp_path("missing.jsonl")).await.unwrap_err();
    assert!(matches!(err, anylm::Error::Io(_)));
}
