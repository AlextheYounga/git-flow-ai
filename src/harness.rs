mod claude;
mod codex;
mod command;
mod paths;
mod pi;
pub(crate) mod time;

use std::env;

use crate::{authorship::AuthorRecord, git::Repo, opencode, prompts::PromptRecord};

pub(crate) use command::command_may_create_commit;
pub(crate) use paths::{path_in_roots, worktree_roots};

const AGENT_MARKERS: [&str; 3] = ["OPENCODE", "OPENCODE_SESSION_ID", "CLAUDE_CODE_SESSION_ID"];
const SESSION_ENV_VARS: [&str; 5] =
    ["GIT_FLOW_SESSION_ID", "OPENCODE_SESSION_ID", "CLAUDE_CODE_SESSION_ID", "PI_SESSION_ID", "CODEX_THREAD_ID"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Harness {
    OpenCode,
    Pi,
    Claude,
    Codex,
}

impl Harness {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::OpenCode => "OpenCode",
            Self::Pi => "Pi",
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Caller {
    pub harness: Option<Harness>,
    pub session_id: Option<String>,
    /// Native session id that may be read from a harness store. It is absent
    /// when the caller supplied an explicit conflicting session override.
    pub passive_session: Option<String>,
}

pub(crate) struct PassiveCapture {
    pub author: Option<AuthorRecord>,
    pub prompts: Vec<PromptRecord>,
}

fn env_nonempty(name: &str) -> Option<String> {
    env::var(name).ok().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}

pub(crate) fn session_from_environment() -> Option<String> {
    SESSION_ENV_VARS.iter().find_map(|name| env_nonempty(name))
}

/// Identify the invoking harness from precise session signals. Generic
/// process markers such as `OPENCODE`, `PI_CODING_AGENT`, or `CODEX_HOME` are
/// inherited configuration and are not conclusive evidence of an agent commit.
pub(crate) fn detect() -> Caller {
    let explicit = env_nonempty("GIT_FLOW_SESSION_ID");
    let opencode = env_nonempty("OPENCODE_SESSION_ID");
    let pi = env_nonempty("PI_SESSION_ID");
    let claude_session = env_nonempty("CLAUDE_CODE_SESSION_ID");
    let claude_marker = env_nonempty("CLAUDECODE");
    let codex = env_nonempty("CODEX_THREAD_ID");
    let (harness, native) = if let Some(session) = pi {
        (Some(Harness::Pi), Some(session))
    } else if let Some(session) = opencode {
        (Some(Harness::OpenCode), Some(session))
    } else if claude_session.is_some() || claude_marker.is_some() {
        (Some(Harness::Claude), claude_session)
    } else if let Some(session) = codex {
        (Some(Harness::Codex), Some(session))
    } else {
        (None, None)
    };
    let session_id = explicit.clone().or_else(|| native.clone());
    let passive_session = match (&explicit, &native) {
        (Some(explicit), Some(native)) if explicit != native => None,
        (_, Some(native)) => Some(native.clone()),
        _ => None,
    };
    Caller { harness, session_id, passive_session }
}

pub(crate) fn capture_passive(
    repo: &Repo,
    caller: &Caller,
    now_ms: i64,
    want_prompts: bool,
    want_author: bool,
) -> PassiveCapture {
    match (caller.harness, caller.passive_session.as_deref()) {
        (Some(Harness::OpenCode), Some(session)) => {
            opencode::exact_session_capture(repo, session, now_ms, want_prompts, want_author).map_or(
                PassiveCapture { author: None, prompts: Vec::new() },
                |capture| PassiveCapture { author: capture.author, prompts: capture.prompts },
            )
        }
        (Some(Harness::Pi), Some(session)) => pi::capture(repo, session, now_ms, want_prompts, want_author).map_or(
            PassiveCapture { author: None, prompts: Vec::new() },
            |capture| PassiveCapture { author: capture.author, prompts: capture.prompts },
        ),
        (Some(Harness::Claude), Some(session)) => claude::capture(repo, session, now_ms, want_prompts, want_author)
            .unwrap_or(PassiveCapture { author: None, prompts: Vec::new() }),
        (Some(Harness::Codex), Some(session)) => codex::capture(repo, session, now_ms, want_prompts, want_author)
            .unwrap_or(PassiveCapture { author: None, prompts: Vec::new() }),
        _ => PassiveCapture { author: None, prompts: Vec::new() },
    }
}

/// Best-effort signal that the current process was launched by a known agent
/// harness. Environment markers identify the invoking environment, not who
/// initiated a particular action.
pub(crate) fn agent_detected() -> bool {
    AGENT_MARKERS.iter().any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()))
}
