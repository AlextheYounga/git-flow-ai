use std::collections::BTreeSet;
use std::path::Path;

use crate::{
    chronology::newest_first,
    config,
    coordination::{
        agents,
        messages::{self, Message},
    },
    git::{Repo, same_path},
    skills::{self, Status as SkillStatus, Target},
    worktree,
};

use super::model::{
    AttentionItem, MessageEntry, MessageList, MessagesSection, ParticipantEntry, ParticipantLocation,
    ParticipantsSection, SkillEntry, SkillScopeSection, SkillsSection, WorktreeEntry, WorktreesSection,
};

const MAX_PARTICIPANTS: usize = 20;
const MAX_MESSAGES: usize = 5;
const MAX_MESSAGE_BODY_CHARS: usize = 500;
const MAX_WORKTREES: usize = 20;

pub(super) fn read_messages(repo: &Repo, branch: Option<&str>) -> MessagesSection {
    let mut section = MessagesSection {
        state: "available".to_owned(),
        branch: branch.map(str::to_owned),
        ..MessagesSection::default()
    };
    match messages::configured_identity_with_source(repo) {
        Ok(Some((identity, source))) => {
            section.identity = Some(identity);
            section.identity_source = Some(source.to_owned());
        }
        Ok(None) => {}
        Err(error) => {
            section.state = "unavailable".to_owned();
            section.detail = Some(error);
            return section;
        }
    }
    if let Some(branch) = branch {
        match messages::pending_for_branch(repo, branch) {
            Ok(pending) => section.pending = message_list(&pending),
            Err(error) => {
                section.state = "unavailable".to_owned();
                section.detail = Some(error);
            }
        }
    }
    section
}

fn message_list(messages: &[Message]) -> MessageList {
    let total = messages.len();
    let entries = messages.iter().take(MAX_MESSAGES).map(message_entry).collect::<Vec<_>>();
    MessageList { total, returned: entries.len(), truncated: total > entries.len(), entries }
}

fn message_entry(message: &Message) -> MessageEntry {
    let total_chars = message.body.chars().count();
    let body_truncated = total_chars > MAX_MESSAGE_BODY_CHARS;
    let body =
        if body_truncated { message.body.chars().take(MAX_MESSAGE_BODY_CHARS).collect() } else { message.body.clone() };
    MessageEntry {
        id: message.id.clone(),
        branch: message.branch.clone(),
        from: message.from.clone(),
        sender_branch: message.sender_branch.clone(),
        commit: message.commit.clone(),
        created_at: message.created_at,
        external: message.external,
        in_reply_to: message.in_reply_to.clone(),
        body,
        body_truncated,
    }
}

pub(super) fn read_participants(repo: &Repo) -> (ParticipantsSection, Vec<ParticipantEntry>) {
    let listed = match agents::list(repo) {
        Ok(listed) => listed,
        Err(error) => {
            return (
                ParticipantsSection {
                    state: "unavailable".to_owned(),
                    detail: Some(error),
                    ..ParticipantsSection::default()
                },
                Vec::new(),
            );
        }
    };
    let all = listed.participants.iter().map(participant_entry).collect::<Vec<_>>();
    let entries = all.iter().take(MAX_PARTICIPANTS).cloned().collect::<Vec<_>>();
    (
        ParticipantsSection {
            state: "available".to_owned(),
            total: all.len(),
            returned: entries.len(),
            truncated: all.len() > entries.len(),
            entries,
            detail: None,
        },
        all,
    )
}

fn participant_entry(report: &agents::AgentReport) -> ParticipantEntry {
    let participant = &report.participant;
    ParticipantEntry {
        id: participant.id.clone(),
        name: participant.name.clone(),
        identity: participant.identity.clone(),
        model: participant.model.clone(),
        task: participant.task.clone(),
        session_id: participant.session_id.clone(),
        locations: participant
            .locations
            .iter()
            .map(|location| ParticipantLocation { path: location.path.clone(), branch: location.branch.clone() })
            .collect(),
        registered_at: participant.registered_at,
        updated_at: participant.updated_at,
        last_observed_activity: report.last_observed_activity.clone(),
    }
}

pub(super) fn read_worktrees(repo: &Repo, participants: &[ParticipantEntry]) -> WorktreesSection {
    let listed = match repo.list_worktrees() {
        Ok(listed) => listed,
        Err(error) => {
            return WorktreesSection {
                state: "unavailable".to_owned(),
                detail: Some(error),
                ..WorktreesSection::default()
            };
        }
    };
    let managed = worktree::managed_branches(repo).unwrap_or_default();
    let managed = managed.into_iter().collect::<BTreeSet<_>>();
    let mut entries = Vec::new();
    for entry in listed.iter() {
        let branch = (!entry.branch.is_empty()).then(|| entry.branch.clone());
        let present = worktree::is_present(&entry.path).ok();
        let (changed_files, diff_stat, untracked_files, last_commit, detail) = match present {
            Some(true) => {
                let changes = super::git_info::read_changes(&entry.path);
                let (changed_files, untracked_files, detail) = match changes {
                    Ok(changes) => (Some(changes.total), Some(changes.untracked), None),
                    Err(_) => (None, None, Some("could not read worktree changes".to_owned())),
                };
                let diff_stat = super::git_info::read_diff_stat(&entry.path).ok();
                let commit = repo.worktree_last_commit(&entry.path).ok().flatten();
                (changed_files, diff_stat, untracked_files, commit, detail)
            }
            Some(false) => (None, None, None, None, Some("worktree directory is missing".to_owned())),
            None => (None, None, None, None, Some("could not inspect worktree directory".to_owned())),
        };
        let reported_participant_ids = participants
            .iter()
            .filter(|participant| {
                participant.locations.iter().any(|location| same_path(Path::new(&location.path), &entry.path))
            })
            .map(|participant| participant.id.clone())
            .collect();
        let message_identity = if present == Some(true) { messages::configured_identity_at(&entry.path) } else { None };
        entries.push(WorktreeEntry {
            path: entry.path.display().to_string(),
            branch: branch.clone(),
            detached: entry.detached || branch.is_none(),
            main: entry.main,
            managed: branch.as_ref().is_some_and(|branch| managed.contains(branch)),
            present,
            changed_files,
            diff_stat,
            untracked_files,
            last_commit_at: last_commit.as_ref().map(|commit| commit.timestamp),
            last_commit_subject: last_commit.map(|commit| commit.subject),
            message_identity,
            reported_participant_ids,
            detail,
        });
    }
    newest_first(&mut entries, |entry| entry.last_commit_at, |left, right| left.path.cmp(&right.path));
    let total = listed.len();
    entries.truncate(MAX_WORKTREES);
    WorktreesSection {
        state: "available".to_owned(),
        total,
        returned: entries.len(),
        truncated: total > entries.len(),
        entries,
        detail: None,
    }
}

pub(super) fn read_skills(repo: &Repo) -> SkillsSection {
    let global = read_skill_scope(Target::Global, None);
    let local = read_skill_scope(Target::Local, Some(repo));
    let state = if global.state == "available" && local.state == "available" {
        "available"
    } else if global.state == "unavailable" && local.state == "unavailable" {
        "unavailable"
    } else {
        "partial"
    };
    SkillsSection { state: state.to_owned(), global, local, detail: None }
}

fn read_skill_scope(target: Target, repo: Option<&Repo>) -> SkillScopeSection {
    let directory = match skills::target_directory(target, repo) {
        Ok(directory) => directory,
        Err(error) => {
            return SkillScopeSection {
                state: "unavailable".to_owned(),
                detail: Some(error.to_string()),
                ..SkillScopeSection::default()
            };
        }
    };
    let path = Some(directory.display().to_string());
    match skills::statuses(&directory) {
        Ok(statuses) => SkillScopeSection {
            state: "available".to_owned(),
            path,
            skills: statuses
                .into_iter()
                .map(|(name, status)| SkillEntry {
                    name,
                    status: match status {
                        SkillStatus::UpToDate => "up_to_date",
                        SkillStatus::Differs => "differs",
                        SkillStatus::Missing => "missing",
                    }
                    .to_owned(),
                })
                .collect(),
            detail: None,
        },
        Err(error) => SkillScopeSection {
            state: "unavailable".to_owned(),
            path,
            detail: Some(error.to_string()),
            ..SkillScopeSection::default()
        },
    }
}

pub(super) fn shared_config_attention(directory: &Path, repo: &Repo) -> Vec<AttentionItem> {
    let shared_path = repo.work_tree().join(".gitflow");
    if !shared_path.is_file() {
        return Vec::new();
    }
    let status = match config::shared_status(directory, &shared_path) {
        Ok(status) => status,
        Err(error) => {
            return vec![AttentionItem {
                kind: "shared_config_invalid".to_owned(),
                message: format!("Shared .gitflow could not be read: {error}"),
            }];
        }
    };
    let mut items = Vec::new();
    if let Some(key) = status.skipped_hook_key {
        items.push(AttentionItem {
            kind: "shared_hook_untrusted".to_owned(),
            message: format!("Shared hook path {key:?} is skipped (set gitflow.shared.trustHooks=true to apply it)"),
        });
    }
    if !status.in_sync {
        items.push(AttentionItem {
            kind: "config_drift".to_owned(),
            message: format!("Shared .gitflow differs from local config: {}", status.differing_keys.join(", ")),
        });
    }
    items
}
