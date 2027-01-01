use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    git::{self, ConfigScope, Repo},
    opencode,
    provenance::{self, CommitInfo, ProvenanceRecord},
};

mod hook;

pub(crate) use hook::{apply_commit_msg_hook, record_commit_hook};

pub(crate) const AUTHORSHIP_NOTES_REF: &str = "refs/notes/authorship";
pub(crate) const AUTHORSHIP_MODE_KEY: &str = "gitflow.authorship.mode";
pub(crate) const AUTHORSHIP_MODEL_KEY: &str = "gitflow.authorship.model";
pub(crate) const SKIP_HOOK_ENV: &str = "GITFLOW_AUTHORSHIP_SKIP";
const MODEL_EMAIL_DOMAIN: &str = "models.invalid";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthorshipMode {
    None,
    Notes,
    Coauthor,
}

impl AuthorshipMode {
    pub(crate) fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" => Self::None,
            "coauthor" => Self::Coauthor,
            _ => Self::Notes,
        }
    }
}

pub(crate) fn mode(repo: &Repo) -> AuthorshipMode {
    let configured =
        git::read_config(repo.work_tree(), AUTHORSHIP_MODE_KEY, &ConfigScope::Default).ok().flatten().or_else(|| {
            let shared_path = repo.work_tree().join(".gitflow");
            if shared_path.is_file() {
                git::read_config(repo.work_tree(), AUTHORSHIP_MODE_KEY, &ConfigScope::File(shared_path)).ok().flatten()
            } else {
                None
            }
        });
    configured.as_deref().map_or(AuthorshipMode::Notes, AuthorshipMode::parse)
}

pub(crate) fn is_release_bump_subject(subject: &str) -> bool {
    subject.starts_with("build: bump version to ")
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct AuthorRecord {
    pub harness: String,
    pub session_id: String,
    pub message_id: String,
    pub time: i64,
    pub provider: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variant: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
}

impl ProvenanceRecord for AuthorRecord {
    fn record_key(&self) -> &str {
        &self.message_id
    }

    fn record_time(&self) -> i64 {
        self.time
    }
}

pub(crate) fn model_identity(provider: &str, model: &str) -> Option<String> {
    let provider = provider.trim();
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    if provider.is_empty() {
        return Some(model.to_owned());
    }
    Some(format!("{provider}/{model}"))
}

pub(crate) fn split_model_name(model: &str) -> (String, String) {
    let trimmed = model.trim();
    if let Some((provider, model)) = trimmed.split_once('/')
        && !provider.trim().is_empty()
        && !model.trim().is_empty()
    {
        return (provider.trim().to_owned(), model.trim().to_owned());
    }
    (String::new(), trimmed.to_owned())
}

pub(crate) fn model_names(records: &[AuthorRecord]) -> Vec<String> {
    records
        .iter()
        .filter_map(|record| model_identity(&record.provider, &record.model))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn clean_label(value: &str) -> String {
    let cleaned: String = value
        .trim()
        .chars()
        .map(|character| if character.is_alphanumeric() || "-_.:/+@".contains(character) { character } else { '-' })
        .collect();
    if cleaned.is_empty() { "model".to_owned() } else { cleaned }
}

fn trailer_email(provider: &str, model: &str) -> String {
    let provider = clean_label(provider).replace('/', "-");
    let model = clean_label(model).replace('/', "-");
    format!("{provider}.{model}@{MODEL_EMAIL_DOMAIN}")
}

pub(crate) fn model_trailer(provider: &str, model: &str) -> Option<String> {
    model_identity(provider, model)?;
    let provider = if provider.trim().is_empty() { "git-flow" } else { provider };
    let identity = format!("{}/{}", clean_label(provider), clean_label(model));
    Some(format!("Co-authored-by: {identity} <{}>", trailer_email(provider, model)))
}

pub(crate) fn author_trailer(record: &AuthorRecord) -> Option<String> {
    model_trailer(&record.provider, &record.model)
}

pub(crate) fn model_trailer_identity(line: &str) -> Option<String> {
    let (key, value) = line.trim().split_once(':')?;
    if !key.trim().eq_ignore_ascii_case("Co-authored-by") {
        return None;
    }
    let value = value.trim();
    let (name, email) = value.rsplit_once('<')?;
    let email = email.strip_suffix('>')?.trim();
    if !email.to_ascii_lowercase().ends_with(&format!("@{MODEL_EMAIL_DOMAIN}")) {
        return None;
    }
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

pub(crate) fn model_trailer_lines(message: &str) -> Vec<String> {
    message
        .lines()
        .filter_map(|line| {
            model_trailer_identity(line)?;
            let (_, value) = line.trim().split_once(':')?;
            Some(format!("Co-authored-by: {}", value.trim()))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(crate) fn model_trailer_names(message: &str) -> Vec<String> {
    message.lines().filter_map(model_trailer_identity).collect::<BTreeSet<_>>().into_iter().collect()
}

pub(crate) fn strip_model_trailers(text: &str) -> String {
    text.lines().filter(|line| model_trailer_identity(line).is_none()).collect::<Vec<_>>().join("\n").trim().to_owned()
}

pub(crate) fn append_model_trailers(repo: &Repo, message: &str, trailers: &[String]) -> Result<String, String> {
    let existing: BTreeSet<String> = model_trailer_lines(message).into_iter().collect();
    let incoming: Vec<String> = trailers
        .iter()
        .filter(|trailer| !existing.contains(*trailer))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if incoming.is_empty() {
        return Ok(message.to_owned());
    }
    repo.interpret_trailers(message, &incoming)
}

pub(crate) fn model_trailers_for_commits(repo: &Repo, commits: &[String]) -> Vec<String> {
    let mut trailers = BTreeSet::new();
    for commit in commits {
        if let Ok(message) = provenance::commit_message(repo, commit) {
            trailers.extend(model_trailer_lines(&message));
        }
    }
    trailers.into_iter().collect()
}

pub(crate) fn capture_branch(repo: &Repo, parent: &str, branch: &str) -> Vec<String> {
    match mode(repo) {
        AuthorshipMode::None => Vec::new(),
        AuthorshipMode::Coauthor => capture_coauthor_commits(repo, parent, branch),
        AuthorshipMode::Notes => capture_notes_branch(repo, parent, branch).unwrap_or_default(),
    }
}

fn capture_coauthor_commits(repo: &Repo, parent: &str, branch: &str) -> Vec<String> {
    let range = format!("{parent}..{branch}");
    let Ok(commits) = provenance::list_commits(repo, &range) else {
        return Vec::new();
    };
    commits
        .into_iter()
        .filter(|commit| !is_release_bump_subject(&commit.subject))
        .filter(|commit| {
            provenance::commit_message(repo, &commit.id).is_ok_and(|message| !model_trailer_lines(&message).is_empty())
        })
        .map(|commit| commit.id)
        .collect()
}

fn capture_notes_branch(repo: &Repo, parent: &str, branch: &str) -> Result<Vec<String>, String> {
    let range = format!("{parent}..{branch}");
    let commits: Vec<CommitInfo> = provenance::list_commits(repo, &range)?
        .into_iter()
        .filter(|commit| !is_release_bump_subject(&commit.subject))
        .collect();
    let mut present = BTreeSet::new();
    let mut missing = Vec::new();
    for commit in &commits {
        let records = provenance::read_records::<AuthorRecord>(repo, AUTHORSHIP_NOTES_REF, &commit.id)?;
        if records.is_empty() {
            missing.push(commit.clone());
        } else {
            present.insert(commit.id.clone());
        }
    }
    if !missing.is_empty() {
        let derived = opencode::derive(repo, &missing, false, true).unwrap_or_default();
        for commit in &missing {
            let Some(entry) = derived.get(&commit.id) else {
                continue;
            };
            if entry.authors.is_empty() {
                continue;
            }
            if provenance::persist_records(repo, AUTHORSHIP_NOTES_REF, &commit.id, &entry.authors).is_ok() {
                present.insert(commit.id.clone());
            }
        }
    }
    Ok(commits.iter().filter(|commit| present.contains(&commit.id)).map(|commit| commit.id.clone()).collect())
}

pub(crate) fn records_for_commits(
    repo: &Repo,
    commits: &[CommitInfo],
    allow_derive: bool,
) -> BTreeMap<String, Vec<AuthorRecord>> {
    let mut result = BTreeMap::new();
    let mut missing = Vec::new();
    for commit in commits {
        match provenance::read_records::<AuthorRecord>(repo, AUTHORSHIP_NOTES_REF, &commit.id) {
            Ok(records) if !records.is_empty() => {
                result.insert(commit.id.clone(), records);
            }
            _ if is_release_bump_subject(&commit.subject) => {}
            _ => missing.push(commit.clone()),
        }
    }
    if missing.is_empty() || !allow_derive || mode(repo) != AuthorshipMode::Notes {
        return result;
    }
    let derived = opencode::derive(repo, &missing, false, true).unwrap_or_default();
    for commit in &missing {
        let Some(entry) = derived.get(&commit.id) else {
            continue;
        };
        if entry.authors.is_empty() {
            continue;
        }
        if provenance::persist_records(repo, AUTHORSHIP_NOTES_REF, &commit.id, &entry.authors).is_ok() {
            result.insert(commit.id.clone(), entry.authors.clone());
        }
    }
    result
}

pub(crate) fn consolidate_onto(repo: &Repo, destination: &str, sources: &[String]) -> Result<bool, String> {
    if mode(repo) != AuthorshipMode::Notes {
        return Ok(false);
    }
    provenance::consolidate_onto::<AuthorRecord>(repo, AUTHORSHIP_NOTES_REF, destination, sources)
}

pub(crate) fn map_rebased(repo: &Repo, old_commits: &[String], parent: &str, branch: &str) -> Result<usize, String> {
    if mode(repo) != AuthorshipMode::Notes {
        return Ok(0);
    }
    provenance::map_rebased::<AuthorRecord>(repo, AUTHORSHIP_NOTES_REF, old_commits, parent, branch)
}

pub(crate) fn install_hook(repo: &Repo) -> Result<(), String> {
    hook::install(repo)
}
