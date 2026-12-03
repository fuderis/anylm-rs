use anylm::completions::sse::{SseEvent, SseParser};

fn ev(event: Option<&str>, data: &str) -> SseEvent {
    SseEvent {
        event: event.map(str::to_string),
        data: data.to_string(),
    }
}

#[test]
fn parses_data_only_events() {
    let mut p = SseParser::new();
    let events = p.push(b"data: {\"a\":1}\n\ndata: [DONE]\n\n");

    assert_eq!(events, vec![ev(None, "{\"a\":1}"), ev(None, "[DONE]")]);
}

#[test]
fn named_events_are_not_lost() {
    // regression: Anthropic sends `event:` before `data:`, and a parser that only looks at
    // blocks starting with `data:` drops everything
    let mut p = SseParser::new();
    let events = p.push(b"event: message_start\ndata: {\"type\":\"message_start\"}\n\n");

    assert_eq!(events, vec![ev(Some("message_start"), "{\"type\":\"message_start\"}")]);
}

#[test]
fn handles_crlf_and_missing_space() {
    let mut p = SseParser::new();
    let events = p.push(b"data:{\"a\":1}\r\n\r\nevent: x\r\ndata: 2\r\n\r\n");

    assert_eq!(events, vec![ev(None, "{\"a\":1}"), ev(Some("x"), "2")]);
}

#[test]
fn events_split_across_chunks_at_any_byte() {
    let raw = "event: e\ndata: {\"text\":\"héllo\"}\n\ndata: second\n\n".as_bytes();

    for cut in 0..raw.len() {
        let mut p = SseParser::new();
        let mut events = p.push(&raw[..cut]);
        events.extend(p.push(&raw[cut..]));

        assert_eq!(
            events,
            vec![ev(Some("e"), "{\"text\":\"héllo\"}"), ev(None, "second")],
            "cut at {cut}"
        );
    }
}

#[test]
fn multi_line_data_comments_and_unknown_fields() {
    let mut p = SseParser::new();
    let events = p.push(b": keep-alive\nid: 7\nretry: 100\ndata: line1\ndata: line2\n\n");

    assert_eq!(events, vec![ev(None, "line1\nline2")]);
}

#[test]
fn blank_lines_without_data_make_no_events() {
    let mut p = SseParser::new();
    assert!(p.push(b"\n\n\n: only a comment\n\nevent: lonely\n\n").is_empty());
}

#[test]
fn finish_dispatches_an_unterminated_event() {
    let mut p = SseParser::new();
    assert!(p.push(b"data: tail").is_empty());

    assert_eq!(p.finish(), vec![ev(None, "tail")]);
    assert!(p.finish().is_empty());
}
