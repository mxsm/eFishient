mod hook_event;
mod hook_transport;

use std::io::{self, BufRead, Write};

// The hook only reports an observation. A closed lamp or output pipe must never
// change a Codex permission decision or turn a successful tool call into an error.
fn handle(input: impl BufRead, mut output: impl Write, publish: impl FnOnce(&serde_json::Value)) {
    let Ok(raw) = serde_json::from_reader::<_, hook_event::HookInput>(input) else {
        return;
    };
    if raw.is_stop() {
        let _ = output.write_all(b"{}\n");
        let _ = output.flush();
    }
    if let Some(event) = raw.normalize() {
        publish(&event);
    }
}

fn main() {
    handle(
        io::stdin().lock(),
        io::stdout().lock(),
        hook_transport::post_event,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reports_approval_without_making_a_decision() {
        let mut output = Vec::new();
        let mut received = None;
        let data = br#"{"hook_event_name":"PermissionRequest","session_id":"s","tool_name":"Bash","tool_input":{"command":"private"}}"#;
        handle(&data[..], &mut output, |event| {
            received = Some(event.clone())
        });
        assert!(output.is_empty());
        assert_eq!(
            received,
            Some(json!({"source":"codex","session":"s","tool":"Bash","event":"attention"}))
        );
    }

    #[test]
    fn stop_acknowledges_even_filtered_events_and_malformed_input_is_quiet() {
        let mut output = Vec::new();
        for name in ["Stop", "SubagentStop"] {
            for agent in [json!(23), json!("child")] {
                output.clear();
                let stop =
                    json!({"hook_event_name": name, "agent_id": agent, "session_id": "parent"})
                        .to_string();
                let mut received = None;
                handle(stop.as_bytes(), &mut output, |event| {
                    received = Some(event.clone())
                });
                assert_eq!(output, b"{}\n");
                assert_eq!(
                    received,
                    agent
                        .as_str()
                        .map(|id| json!({"source":"codex","session":id,"event":"end"}))
                );
            }
        }
        output.clear();
        handle(&b"broken"[..], &mut output, |_| panic!("unexpected event"));
        assert!(output.is_empty());
    }
}
