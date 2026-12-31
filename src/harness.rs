use std::env;

const AGENT_MARKERS: [&str; 3] = ["OPENCODE", "OPENCODE_SESSION_ID", "CLAUDE_CODE_SESSION_ID"];

/// Best-effort signal that the current process was launched by a known agent
/// harness. Environment markers identify the invoking environment, not who
/// initiated a particular action.
pub(crate) fn agent_detected() -> bool {
    AGENT_MARKERS.iter().any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()))
}
