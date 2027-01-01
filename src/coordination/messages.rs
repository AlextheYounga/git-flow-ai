use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::git::{ConfigScope, Repo, output_detail, read_config};

mod sync;

pub(crate) use sync::{SyncOutcome, sync};

pub(crate) const MESSAGES_BRANCH: &str = "git-flow/messages";
pub(crate) const MESSAGES_REF: &str = "refs/heads/git-flow/messages";
pub(crate) const IDENTITY_KEY: &str = "gitflow.messages.identity";

const META_MARKER: &str = "--git-flow-meta--";
const KIND_MESSAGE: &str = "message";
const KIND_REPLY: &str = "reply";
const KIND_RESOLVE: &str = "resolve";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Message {
    pub id: String,
    pub kind: String,
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_reply_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolves: Option<String>,
    pub body: String,
}

pub(crate) struct Inbox {
    pub identity: String,
    pub messages: Vec<Message>,
    pub threads: Vec<Vec<Message>>,
}

pub(crate) struct ResolveOutcome {
    pub message_id: String,
    pub already_resolved: bool,
}

pub(crate) fn identity(repo: &Repo) -> Result<String, String> {
    configured_identity(repo)?
        .ok_or_else(|| format!("no message identity configured; set {IDENTITY_KEY} or git user.email"))
}

pub(crate) fn configured_identity(repo: &Repo) -> Result<Option<String>, String> {
    Ok(configured_identity_with_source(repo)?.map(|(identity, _)| identity))
}

/// Best-effort identity lookup for an observed worktree. Missing or unreadable
/// worktrees simply have no reported identity, like other observed worktree
/// facts.
pub(crate) fn configured_identity_at(directory: &Path) -> Option<String> {
    let repo = Repo::open(directory).ok()?;
    configured_identity(&repo).ok().flatten()
}

pub(crate) fn configured_identity_with_source(repo: &Repo) -> Result<Option<(String, &'static str)>, String> {
    for (key, source) in [(IDENTITY_KEY, IDENTITY_KEY), ("user.email", "user.email")] {
        let configured = read_config(repo.work_tree(), key, &ConfigScope::Default)
            .map_err(|error| format!("read message identity from {key}: {error}"))?;
        if let Some(value) = configured.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()) {
            return validate_identity(&value).map(|identity| Some((identity, source)));
        }
    }
    Ok(None)
}

pub(crate) fn send(repo: &Repo, to: &str, body: &str) -> Result<String, String> {
    let from = identity(repo)?;
    let to = validate_identity(to)?;
    validate_body(body)?;
    let message = compose_message(KIND_MESSAGE, &from, &to, None, None, body);
    append_commit(repo, &message)
}

pub(crate) fn reply(
    repo: &Repo,
    target_reference: &str,
    to_override: Option<&str>,
    body: &str,
) -> Result<(String, String), String> {
    let from = identity(repo)?;
    let messages = load_messages(repo)?;
    let target = find_message(&messages, target_reference)?;
    let recipient = match to_override {
        Some(to) => validate_identity(to)?,
        None => target.from.clone(),
    };
    validate_body(body)?;
    let message = compose_message(KIND_REPLY, &from, &recipient, Some(&target.id), None, body);
    let commit = append_commit(repo, &message)?;
    Ok((commit, recipient))
}

pub(crate) fn resolve(repo: &Repo, target_reference: &str) -> Result<ResolveOutcome, String> {
    let current = identity(repo)?;
    let messages = load_messages(repo)?;
    let target = find_message(&messages, target_reference)?;
    if !same_identity(&target.to, &current) {
        return Err(format!("message '{}' is addressed to {}, not {current}", target.id, target.to));
    }
    if messages.iter().any(|message| {
        message.kind == KIND_RESOLVE
            && message.resolves.as_deref() == Some(target.id.as_str())
            && same_identity(&message.to, &current)
    }) {
        return Ok(ResolveOutcome { message_id: target.id.clone(), already_resolved: true });
    }
    let resolution = compose_message(KIND_RESOLVE, &current, &current, None, Some(&target.id), "Resolved.");
    append_commit(repo, &resolution)?;
    Ok(ResolveOutcome { message_id: target.id.clone(), already_resolved: false })
}

pub(crate) fn inbox(repo: &Repo, include_threads: bool) -> Result<Inbox, String> {
    let current = identity(repo)?;
    inbox_for(repo, &current, include_threads)
}

/// Read the unresolved inbox for an explicit identity without changing the
/// caller's configured identity or resolving anything on that identity's
/// behalf.
pub(crate) fn inbox_for(repo: &Repo, identity: &str, include_threads: bool) -> Result<Inbox, String> {
    let current = validate_identity(identity)?;
    let messages = load_messages(repo)?;
    let resolved = messages
        .iter()
        .filter(|message| {
            message.kind == KIND_RESOLVE && same_identity(&message.to, &current) && message.resolves.is_some()
        })
        .filter_map(|message| message.resolves.clone())
        .collect::<BTreeSet<_>>();
    let pending = messages
        .iter()
        .filter(|message| {
            matches!(message.kind.as_str(), KIND_MESSAGE | KIND_REPLY)
                && same_identity(&message.to, &current)
                && !resolved.contains(&message.id)
        })
        .cloned()
        .collect::<Vec<_>>();
    let threads = if include_threads { threads_for(&messages, &pending) } else { Vec::new() };
    Ok(Inbox { identity: current, messages: pending, threads })
}

pub(crate) fn pending_count(repo: &Repo) -> Result<Option<(String, usize)>, String> {
    let Ok(current) = identity(repo) else {
        return Ok(None);
    };
    let inbox = inbox(repo, false)?;
    Ok((!inbox.messages.is_empty()).then_some((current, inbox.messages.len())))
}

fn threads_for(messages: &[Message], pending: &[Message]) -> Vec<Vec<Message>> {
    let index = messages.iter().map(|message| (message.id.clone(), message)).collect::<BTreeMap<_, _>>();
    let mut roots = Vec::new();
    for message in pending {
        let root = thread_root(message, &index);
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
        .into_iter()
        .map(|root| {
            messages
                .iter()
                .filter(|message| message.kind != KIND_RESOLVE && thread_root(message, &index) == root)
                .cloned()
                .collect()
        })
        .collect()
}

fn thread_root(message: &Message, index: &BTreeMap<String, &Message>) -> String {
    let mut current = message;
    let mut visited = BTreeSet::new();
    while let Some(parent_id) = current.in_reply_to.as_deref() {
        if !visited.insert(parent_id.to_owned()) {
            break;
        }
        let Some(parent) = index.get(parent_id).copied() else {
            break;
        };
        current = parent;
    }
    current.id.clone()
}

pub(crate) fn load_messages(repo: &Repo) -> Result<Vec<Message>, String> {
    if !repo.ref_exists(MESSAGES_REF).map_err(|error| format!("check message trunk: {error}"))? {
        return Ok(Vec::new());
    }
    let output = repo
        .output(["rev-list", "--reverse", "--no-merges", MESSAGES_REF])
        .map_err(|error| format!("list message trunk commits: {error}"))?;
    if !output.status.success() {
        return Err(format!("list message trunk commits: {}", output_detail(&output)));
    }
    let mut messages = Vec::new();
    for id in String::from_utf8_lossy(&output.stdout).lines().map(str::trim).filter(|line| !line.is_empty()) {
        let output =
            repo.output(["cat-file", "commit", id]).map_err(|error| format!("read message commit {id}: {error}"))?;
        if !output.status.success() {
            return Err(format!("read message commit {id}: {}", output_detail(&output)));
        }
        let raw = String::from_utf8(output.stdout).map_err(|_| format!("message commit {id} is not valid UTF-8"))?;
        if let Some(message) = parse_commit_message(id, &raw)? {
            messages.push(message);
        }
    }
    Ok(messages)
}

fn parse_commit_message(id: &str, raw: &str) -> Result<Option<Message>, String> {
    let Some((_, body_with_message)) = raw.split_once("\n\n") else {
        return Ok(None);
    };
    let marker = format!("\n\n{META_MARKER}\n");
    let Some(index) = body_with_message.rfind(&marker) else {
        return Ok(None);
    };
    let body = body_with_message[..index].to_owned();
    let metadata = &body_with_message[index + marker.len()..];
    let mut kind = None;
    let mut from = None;
    let mut to = None;
    let mut in_reply_to = None;
    let mut resolves = None;
    for line in metadata.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "Kind" => kind = Some(value.to_owned()),
            "From" => from = Some(value.to_owned()),
            "To" => to = Some(value.to_owned()),
            "In-Reply-To" => in_reply_to = Some(value.to_owned()),
            "Resolves" => resolves = Some(value.to_owned()),
            _ => {}
        }
    }
    let (Some(kind), Some(from), Some(to)) = (kind, from, to) else {
        return Err(format!("malformed coordination metadata in commit {id}"));
    };
    if !matches!(kind.as_str(), KIND_MESSAGE | KIND_REPLY | KIND_RESOLVE) {
        return Err(format!("unknown coordination message kind '{kind}' in commit {id}"));
    }
    Ok(Some(Message { id: id.to_owned(), kind, from, to, in_reply_to, resolves, body }))
}

fn find_message<'a>(messages: &'a [Message], reference: &str) -> Result<&'a Message, String> {
    let reference = reference.trim();
    if reference.is_empty() {
        return Err("message id cannot be empty".to_owned());
    }
    let matches = messages
        .iter()
        .filter(|message| {
            message.kind != KIND_RESOLVE && (message.id == reference || message.id.starts_with(reference))
        })
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [] => Err(format!("message '{reference}' not found")),
        [message] => Ok(*message),
        _ => Err(format!("message id '{reference}' is ambiguous")),
    }
}

pub(super) fn trunk_tip(repo: &Repo) -> Result<Option<String>, String> {
    let revision = format!("{MESSAGES_REF}^{{commit}}");
    let output = repo
        .output(["rev-parse", "--verify", "--quiet", &revision])
        .map_err(|error| format!("resolve message trunk: {error}"))?;
    if !output.status.success() {
        return Ok(None);
    }
    let tip = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok((!tip.is_empty()).then_some(tip))
}

pub(super) fn empty_tree(repo: &Repo) -> Result<String, String> {
    let output = repo.output_with_input(["mktree"], b"").map_err(|error| format!("create empty tree: {error}"))?;
    if !output.status.success() {
        return Err(format!("create empty tree: {}", output_detail(&output)));
    }
    let tree = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if tree.is_empty() {
        return Err("git mktree returned an empty object id".to_owned());
    }
    Ok(tree)
}

pub(super) fn commit_tree(repo: &Repo, tree: &str, parents: &[&str], message: &str) -> Result<String, String> {
    let mut args = vec!["commit-tree".to_owned(), tree.to_owned()];
    for parent in parents {
        args.push("-p".to_owned());
        args.push((*parent).to_owned());
    }
    args.push("-F".to_owned());
    args.push("-".to_owned());
    let output =
        repo.output_with_input(args, message.as_bytes()).map_err(|error| format!("create message commit: {error}"))?;
    if !output.status.success() {
        return Err(format!("create message commit: {}", output_detail(&output)));
    }
    let commit = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if commit.is_empty() {
        return Err("git commit-tree returned an empty commit id".to_owned());
    }
    Ok(commit)
}

fn append_commit(repo: &Repo, message: &str) -> Result<String, String> {
    let tree = empty_tree(repo)?;
    let mut last_error = String::new();
    for _ in 0..8 {
        let old = trunk_tip(repo)?;
        let parents = old.iter().map(String::as_str).collect::<Vec<_>>();
        let commit = commit_tree(repo, &tree, &parents, message)?;
        let mut args = vec!["update-ref".to_owned(), MESSAGES_REF.to_owned(), commit.clone()];
        if let Some(old) = old.as_deref() {
            args.push(old.to_owned());
        }
        let output = repo.output(args).map_err(|error| format!("update message trunk: {error}"))?;
        if output.status.success() {
            return Ok(commit);
        }
        last_error = output_detail(&output);
    }
    Err(format!("append to message trunk: {last_error}"))
}

fn compose_message(
    kind: &str,
    from: &str,
    to: &str,
    in_reply_to: Option<&str>,
    resolves: Option<&str>,
    body: &str,
) -> String {
    let mut message = String::new();
    message.push_str(body);
    message.push_str("\n\n");
    message.push_str(META_MARKER);
    message.push('\n');
    message.push_str(&format!("Kind: {kind}\n"));
    message.push_str(&format!("From: {from}\n"));
    message.push_str(&format!("To: {to}\n"));
    if let Some(in_reply_to) = in_reply_to {
        message.push_str(&format!("In-Reply-To: {in_reply_to}\n"));
    }
    if let Some(resolves) = resolves {
        message.push_str(&format!("Resolves: {resolves}\n"));
    }
    message
}

pub(crate) fn validate_identity(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("message identity cannot be empty".to_owned());
    }
    if trimmed.chars().any(|character| character.is_control()) {
        return Err("message identity cannot contain control characters".to_owned());
    }
    Ok(trimmed.to_owned())
}

fn validate_body(body: &str) -> Result<(), String> {
    if body.trim().is_empty() {
        return Err("message text cannot be empty".to_owned());
    }
    Ok(())
}

pub(crate) fn same_identity(left: &str, right: &str) -> bool {
    left.trim().eq_ignore_ascii_case(right.trim())
}
