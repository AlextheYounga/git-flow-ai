use std::{
    collections::BTreeSet,
    env, fs,
    path::Path,
    slice::from_ref,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    authorship::{self, AUTHORSHIP_NOTES_REF, AuthorRecord, AuthorshipMode, SKIP_HOOK_ENV, split_model_name},
    coordination::agents,
    git::{self, ConfigScope, Repo},
    harness::{self, Caller},
    prompts::{self, PROMPT_NOTES_REF, PromptRecord},
    provenance,
};

mod binding;

pub(crate) const ENFORCEMENT_KEY: &str = "gitflow.agents.enforcement";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Enforcement {
    Block,
    Warn,
}

struct ResolvedCapture {
    author: Option<AuthorRecord>,
    prompts: Vec<PromptRecord>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

fn skip_requested() -> bool {
    env::var_os(SKIP_HOOK_ENV).is_some()
}

fn open_repo() -> Option<Repo> {
    Repo::open(Path::new(".")).ok()
}

fn configured_setting(repo: &Repo, key: &str) -> Option<String> {
    let values = git::read_config(repo.work_tree(), key, &ConfigScope::Default).ok().flatten();
    values.or_else(|| {
        let shared = repo.work_tree().join(".gitflow");
        shared
            .is_file()
            .then(|| git::read_config(repo.work_tree(), key, &ConfigScope::File(shared)).ok().flatten())
            .flatten()
    })
}

fn enforcement(repo: &Repo) -> Enforcement {
    match configured_setting(repo, ENFORCEMENT_KEY).as_deref().map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("warn") => Enforcement::Warn,
        _ => Enforcement::Block,
    }
}

fn registration_route() -> String {
    "Choose a stable session id for this agent session and register it locally:\n\
     \x20 git flow agents register --name <agent-name> --task <task> --model <provider>/<model> --session <session-id>\n\
     Then export the same session id for commits and retry:\n\
     \x20 export GIT_FLOW_SESSION_ID=<session-id>\n\
     \x20 git commit ...\n\
     Or set 'gitflow.agents.enforcement=warn' to allow commits from unidentified agent sessions."
        .to_owned()
}

/// Pre-commit enforcement: only a positively identified agent harness with no
/// identifiable session is gated. Humans, unknown callers, CI, and generic
/// inherited markers are never blocked. Prompt or model absence alone never
/// blocks.
pub(crate) fn pre_commit() -> Result<(), String> {
    let Some(repo) = open_repo() else {
        return Ok(());
    };
    let caller = harness::detect();
    let identified = caller.passive_session.is_some()
        || caller
            .session_id
            .as_deref()
            .is_some_and(|session| agents::registered_model_for_session(&repo, session).is_some());
    if let Some(harness) = caller.harness
        && !identified
    {
        let detail = format!(
            "git-flow: blocked commit from {} without an identified session.\n{}",
            harness.label(),
            registration_route()
        );
        return match enforcement(&repo) {
            Enforcement::Block => Err(detail),
            Enforcement::Warn => {
                eprintln!(
                    "git-flow: warning: commit from {} has no identified session; allowing because gitflow.agents.enforcement=warn.\n{}",
                    harness.label(),
                    registration_route()
                );
                Ok(())
            }
        };
    }
    Ok(())
}

/// Commit-msg stage: in coauthor mode, append the public model trailer while
/// honoring the release-bump exclusion. Captured context is never written to
/// note refs here.
pub(crate) fn commit_msg(message_file: &Path) -> Result<(), String> {
    if skip_requested() {
        return Ok(());
    }
    let Some(repo) = open_repo() else {
        return Ok(());
    };
    let message = fs::read_to_string(message_file)
        .map_err(|error| format!("read commit message {}: {error}", message_file.display()))?;
    if authorship::mode(&repo) != AuthorshipMode::Coauthor {
        return Ok(());
    }
    if message.lines().next().is_some_and(|subject| authorship::is_release_bump_subject(subject.trim())) {
        return Ok(());
    }
    let caller = harness::detect();
    let Some(author) = resolve_capture(&repo, &caller, now_ms(), false, true).author else {
        return Ok(());
    };
    let Some(trailer) = authorship::author_trailer(&author) else {
        return Ok(());
    };
    let updated = authorship::append_model_trailers(&repo, &message, &[trailer])?;
    if updated != message {
        fs::write(message_file, updated)
            .map_err(|error| format!("write commit message {}: {error}", message_file.display()))?;
    }
    Ok(())
}

/// Post-commit stage: resolve the successful commit's exact session context
/// live and attach captured prompts and private notes-mode authorship. Always
/// fails open to avoid failing a commit that already exists.
#[expect(clippy::unnecessary_wraps, reason = "hook entrypoints share a fallible dispatcher interface")]
pub(crate) fn post_commit() -> Result<(), String> {
    let Some(repo) = open_repo() else {
        return Ok(());
    };
    let Some(commit) = binding::commit_info(&repo, "HEAD") else {
        return Ok(());
    };
    let subject = commit.message.lines().next().unwrap_or_default().trim();
    let release_bump = authorship::is_release_bump_subject(subject);
    let merge = commit.parents.len() > 1;
    let mode = authorship::mode(&repo);
    let prompts_enabled = prompts::prompts_enabled(&repo);
    let want_author = !skip_requested() && mode == AuthorshipMode::Notes && !release_bump && !merge;
    if !prompts_enabled && !want_author {
        return Ok(());
    }
    let caller = harness::detect();
    let captured = resolve_capture(&repo, &caller, now_ms(), prompts_enabled, want_author);
    if want_author && let Some(author) = captured.author {
        let author = author_for_commit(author, &commit.commit);
        let _ = persist_author_preserving_existing(&repo, &commit.commit, &author);
    }
    if prompts_enabled && !captured.prompts.is_empty() {
        let _ = persist_prompts_preserving_existing(&repo, &commit.commit, &captured.prompts);
    }
    Ok(())
}

fn resolve_capture(
    repo: &Repo,
    caller: &Caller,
    now_ms: i64,
    want_prompts: bool,
    want_author: bool,
) -> ResolvedCapture {
    let passive = harness::capture_passive(repo, caller, now_ms, want_prompts, want_author);
    let prompts = if want_prompts { passive.prompts } else { Vec::new() };
    let mut author = if want_author { passive.author } else { None };
    if want_author && author.is_none() {
        author = registered_author(repo, caller.session_id.as_deref(), now_ms);
    }
    if want_author && author.is_none() {
        author = configured_author(repo, now_ms);
    }
    ResolvedCapture { author, prompts }
}

fn registered_author(repo: &Repo, session_id: Option<&str>, now_ms: i64) -> Option<AuthorRecord> {
    let session_id = session_id?;
    let (model, agent, matched_session) = agents::registered_model_for_session(repo, session_id)?;
    author_from_model(&model, agent.as_deref(), Some(matched_session.as_deref().unwrap_or(session_id)), "agent", now_ms)
}

fn configured_author(repo: &Repo, now_ms: i64) -> Option<AuthorRecord> {
    let model = configured_setting(repo, authorship::AUTHORSHIP_MODEL_KEY)?;
    author_from_model(&model, None, None, "model", now_ms)
}

fn author_from_model(
    model: &str,
    agent: Option<&str>,
    session_id: Option<&str>,
    kind: &str,
    now_ms: i64,
) -> Option<AuthorRecord> {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (provider, model) = split_model_name(trimmed);
    if model.trim().is_empty() {
        return None;
    }
    Some(AuthorRecord {
        harness: "git-flow".to_owned(),
        session_id: session_id.unwrap_or_default().to_owned(),
        message_id: format!("git-flow:{kind}:pending"),
        time: now_ms,
        provider,
        model,
        variant: String::new(),
        agent: agent.unwrap_or_default().to_owned(),
    })
}

fn author_for_commit(mut author: AuthorRecord, commit: &str) -> AuthorRecord {
    if author.message_id.starts_with("git-flow:agent:") {
        author.message_id = format!("git-flow:agent:{commit}");
    } else if author.message_id.starts_with("git-flow:model:") {
        author.message_id = format!("git-flow:model:{commit}");
    }
    author
}

fn session_set_compatible<'a>(existing: impl Iterator<Item = &'a str>, incoming: &BTreeSet<&str>) -> bool {
    let existing: BTreeSet<&str> = existing.collect();
    !existing.is_empty() && existing == *incoming
}

fn persist_author_preserving_existing(repo: &Repo, commit: &str, author: &AuthorRecord) -> Result<bool, String> {
    let existing = provenance::read_records::<AuthorRecord>(repo, AUTHORSHIP_NOTES_REF, commit)?;
    if !existing.is_empty() {
        let incoming = BTreeSet::from([author.session_id.as_str()]);
        if !session_set_compatible(existing.iter().map(|record| record.session_id.as_str()), &incoming) {
            return Ok(false);
        }
    }
    provenance::persist_records(repo, AUTHORSHIP_NOTES_REF, commit, from_ref(author))
}

fn persist_prompts_preserving_existing(repo: &Repo, commit: &str, prompts: &[PromptRecord]) -> Result<bool, String> {
    let existing = provenance::read_records::<PromptRecord>(repo, PROMPT_NOTES_REF, commit)?;
    let incoming: BTreeSet<&str> = prompts.iter().map(|record| record.session_id.as_str()).collect();
    if !existing.is_empty()
        && !session_set_compatible(existing.iter().map(|record| record.session_id.as_str()), &incoming)
    {
        return Ok(false);
    }
    provenance::persist_records(repo, PROMPT_NOTES_REF, commit, prompts)
}
