use std::fmt;

use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor},
};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct HookInput {
    hook_event_name: Value,
    agent_id: Value,
    session_id: Value,
    kind: Value,
    turn_id: Value,
    tool_name: Value,
    tool_use_id: Value,
}

// Accept a JSON object only. Ignore tool arguments, output and the prompt
// directly in the input stream, even when they precede the event name.
impl<'de> Deserialize<'de> for HookInput {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "snake_case")]
        enum Field {
            HookEventName,
            AgentId,
            SessionId,
            Kind,
            TurnId,
            ToolName,
            ToolUseId,
            #[serde(other)]
            Other,
        }
        struct HookVisitor;
        impl<'de> Visitor<'de> for HookVisitor {
            type Value = HookInput;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Codex hook event object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<HookInput, M::Error> {
                let mut input = HookInput::default();
                while let Some(field) = map.next_key::<Field>()? {
                    match field {
                        Field::HookEventName => input.hook_event_name = map.next_value()?,
                        Field::AgentId => input.agent_id = map.next_value()?,
                        Field::SessionId => input.session_id = map.next_value()?,
                        Field::Kind => input.kind = map.next_value()?,
                        Field::TurnId => input.turn_id = map.next_value()?,
                        Field::ToolName => input.tool_name = map.next_value()?,
                        Field::ToolUseId => input.tool_use_id = map.next_value()?,
                        Field::Other => {
                            map.next_value::<de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(input)
            }
        }
        deserializer.deserialize_map(HookVisitor)
    }
}

// Match the existing receiver's Python hook for optional, occasionally malformed IDs.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty())
}

impl HookInput {
    pub(super) fn is_stop(&self) -> bool {
        matches!(self.hook_event_name.as_str(), Some("Stop" | "SubagentStop"))
    }
    /// The receiver classifies tool interfaces by the original tool name.
    pub(super) fn normalize(&self) -> Option<Value> {
        let name = self.hook_event_name.as_str()?;
        // Codex supplies the parent session_id when a subagent fires a hook.
        let session =
            if matches!(name, "SubagentStart" | "SubagentStop") || !self.agent_id.is_null() {
                nonempty(&self.agent_id).filter(|id| {
                    Some(*id) != self.session_id.as_str()
                        && id.chars().count() <= 256
                        && !id.chars().any(|c| c.is_whitespace() || c.is_control())
                })?
            } else {
                nonempty(&self.session_id)?
            };
        let tool = nonempty(&self.tool_name).filter(|s| {
            s.len() <= 256
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
        });
        let action = tool.map(|s| s.strip_prefix("functions.").unwrap_or(s));
        let asks_user = matches!(
            action,
            Some("request_user_input" | "request_user_input_async")
        );
        let waits = matches!(
            action,
            Some(
                "wait"
                    | "wait_agent"
                    | "wait_threads"
                    | "sleep"
                    | "collaboration.wait_agent"
                    | "clock.sleep"
            )
        );
        let event = match name {
            "UserPromptSubmit" | "SubagentStart" => "begin",
            "PreModelRequest" if self.kind.as_str() != Some("background_compaction") => "waiting",
            "PreToolUse" if asks_user => "attention",
            "PreToolUse" | "PostToolUse" if waits => "waiting",
            "PreToolUse" => "tool_start",
            // PreToolUse already announced this question with its call ID.
            "PermissionRequest" if asks_user && !truthy(&self.tool_use_id) => return None,
            "PermissionRequest" => "attention",
            "PostToolUse" => "tool_end",
            "Stop" | "Interrupt" | "SubagentStop" => "end",
            "SessionEnd" => "detach",
            _ => return None,
        };
        let mut output = json!({"source": "codex", "session": session, "event": event});
        for (key, value) in [
            ("turn", nonempty(&self.turn_id)),
            ("tool", tool),
            ("call", nonempty(&self.tool_use_id)),
        ] {
            if let Some(s) = value {
                output[key] = Value::from(s);
            }
        }
        Some(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normalize(raw: &Value) -> Option<Value> {
        serde_json::from_value::<HookInput>(raw.clone())
            .ok()?
            .normalize()
    }

    #[test]
    fn reads_only_object_fields_and_acknowledges_stop_even_if_it_is_not_forwarded() {
        assert!(serde_json::from_str::<HookInput>(r#"["Stop","s"]"#).is_err());
        let data = format!(
            r#"{{"tool_response":"{}","hook_event_name":"Stop"}}"#,
            "z".repeat(1024 * 1024)
        );
        let stop: HookInput = serde_json::from_reader(data.as_bytes()).unwrap();
        assert!(stop.is_stop());
        assert_eq!(stop.normalize(), None);
    }

    #[test]
    fn forwards_only_identifiers_for_root_events() {
        for (name, event) in [
            ("UserPromptSubmit", "begin"),
            ("PreModelRequest", "waiting"),
            ("PreToolUse", "tool_start"),
            ("PermissionRequest", "attention"),
            ("PostToolUse", "tool_end"),
            ("Stop", "end"),
            ("Interrupt", "end"),
            ("SessionEnd", "detach"),
        ] {
            let raw = json!({
                "hook_event_name": name, "session_id": "s", "turn_id": "t", "tool_use_id": "call-a",
                "tool_name": "functions.exec_command", "tool_input": {"cmd": "private"},
                "prompt": "private", "transcript_path": "private", "tool_response": "private",
            });
            assert_eq!(
                normalize(&raw),
                Some(json!({
                    "source":"codex", "session":"s", "turn":"t", "tool":"functions.exec_command",
                    "call":"call-a", "event":event,
                }))
            );
        }
    }

    #[test]
    fn subagent_lifecycle_and_work_belong_to_the_child() {
        for (name, event) in [
            ("SubagentStart", "begin"),
            ("PreModelRequest", "waiting"),
            ("PreToolUse", "tool_start"),
            ("PermissionRequest", "attention"),
            ("PostToolUse", "tool_end"),
            ("Stop", "end"),
            ("SubagentStop", "end"),
        ] {
            let raw = json!({"hook_event_name":name, "session_id":"parent", "agent_id":"child",
                             "turn_id":"turn-1", "agent_type":"worker", "last_assistant_message":"private"});
            assert_eq!(
                normalize(&raw),
                Some(json!({"event":event,"source":"codex","session":"child","turn":"turn-1"}))
            );
        }
        for name in ["SubagentStart", "SubagentStop"] {
            let mut raw = json!({"session_id":"parent","hook_event_name":name});
            assert_eq!(normalize(&raw), None);
            for child in [
                Value::Null,
                json!(false),
                json!(42),
                json!({}),
                json!(""),
                json!("parent"),
                json!(" "),
                json!("child\n"),
                json!("x".repeat(257)),
            ] {
                raw["agent_id"] = child;
                assert_eq!(normalize(&raw), None);
            }
        }
    }

    #[test]
    fn preserves_question_identity_and_separates_wait_tools_from_work() {
        for name in ["request_user_input", "functions.request_user_input_async"] {
            let mut raw = json!({"hook_event_name":"PreToolUse", "session_id":"s", "tool_name":name, "tool_use_id":"first"});
            let first = normalize(&raw).unwrap();
            assert_eq!(first["event"], "attention");
            raw["hook_event_name"] = "PermissionRequest".into();
            assert_eq!(normalize(&raw), Some(first));
            raw["tool_use_id"] = Value::Null;
            assert_eq!(normalize(&raw), None);
            raw["hook_event_name"] = "PostToolUse".into();
            assert_eq!(normalize(&raw).unwrap()["event"], "tool_end");
        }
        for name in [
            "wait",
            "functions.wait_agent",
            "functions.wait_threads",
            "sleep",
            "collaboration.wait_agent",
            "clock.sleep",
        ] {
            for hook in ["PreToolUse", "PostToolUse"] {
                let raw = json!({"hook_event_name":hook, "session_id":"s", "tool_name":name});
                assert_eq!(normalize(&raw).unwrap()["event"], "waiting");
            }
        }
        for name in [
            "Bash",
            "mcp__codex_apps__gmail__get_thread",
            "custom-Tool.42",
        ] {
            let raw = json!({"hook_event_name":"PreToolUse", "session_id":"s", "tool_name":name});
            assert_eq!(normalize(&raw).unwrap()["tool"], name);
        }
    }

    #[test]
    fn skips_background_activity_and_rejects_invalid_identifiers() {
        for raw in [
            Value::Null,
            json!({"session_id":"", "hook_event_name":"Stop"}),
            json!({"session_id":42, "hook_event_name":"Stop"}),
            json!({"session_id":"s", "hook_event_name":"Other"}),
            json!({"session_id":"s", "hook_event_name":"PreToolUse", "agent_id":42}),
            json!({"session_id":"s", "hook_event_name":"PreModelRequest", "kind":"background_compaction"}),
        ] {
            assert_eq!(normalize(&raw), None);
        }
        let short = "x".repeat(256);
        let long = "x".repeat(257);
        for name in ["cmd /c private", "路径", long.as_str(), ""] {
            let raw = json!({"hook_event_name":"PermissionRequest", "session_id":"s", "agent_id":null,
                             "tool_name":name, "tool_use_id":false, "turn_id":""});
            assert_eq!(
                normalize(&raw),
                Some(json!({"source":"codex","session":"s","event":"attention"}))
            );
        }
        let raw = json!({"session_id":"s","hook_event_name":"PreToolUse","tool_name":short});
        assert_eq!(normalize(&raw).unwrap()["tool"], short);
    }
}
