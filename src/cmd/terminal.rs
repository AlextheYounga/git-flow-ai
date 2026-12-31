use std::{
    env,
    io::{self, IsTerminal},
};

const HARNESS_MARKERS: [&str; 3] = ["OPENCODE", "OPENCODE_SESSION_ID", "CLAUDE_CODE_SESSION_ID"];

pub(in crate::cmd) fn agent_harness_detected() -> bool {
    HARNESS_MARKERS.iter().any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()))
}

pub(in crate::cmd) fn human_interactive_terminal() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal() && !agent_harness_detected()
}
