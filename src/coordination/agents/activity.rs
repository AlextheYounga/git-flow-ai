use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::{
    coordination::{format_timestamp, messages},
    git::Repo,
};

use super::AgentRecord;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ObservedActivity {
    pub observed_at: i64,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub summary: String,
}

impl ObservedActivity {
    pub(crate) fn describe(&self) -> String {
        let mut parts = vec![format_timestamp(self.observed_at)];
        if let Some(branch) = self.branch.as_deref() {
            parts.push(branch.to_owned());
        }
        if let Some(actor) = self.actor.as_deref() {
            parts.push(actor.to_owned());
        }
        if let Some(commit) = self.commit.as_deref() {
            parts.push(commit[..commit.len().min(7)].to_owned());
        }
        parts.push(self.summary.clone());
        parts.join(" · ")
    }
}

pub(super) fn latest_activity(
    repo: &Repo,
    record: &AgentRecord,
    message_activity: &BTreeMap<String, messages::MessageActivity>,
) -> Option<ObservedActivity> {
    let mut latest: Option<ObservedActivity> = None;
    let branches = record
        .locations
        .iter()
        .filter_map(|location| location.branch.as_deref())
        .filter(|branch| !branch.is_empty())
        .collect::<BTreeSet<_>>();
    for branch in branches {
        if let Some(activity) = branch_reflog_activity(repo, branch) {
            latest = Some(select_later(latest, activity));
        }
    }
    if let Some(identity) = record.identity.as_deref()
        && let Some(activity) = message_activity.get(identity)
    {
        let branch = (!activity.branch.is_empty()).then(|| activity.branch.clone());
        let summary = match activity.action.as_str() {
            "replied" => format!("replied to message {}", short_message_id(&activity.message_id)),
            "deleted" => format!("deleted message {}", short_message_id(&activity.message_id)),
            _ => "sent a message".to_owned(),
        };
        latest = Some(select_later(
            latest,
            ObservedActivity {
                observed_at: activity.observed_at,
                kind: "message".to_owned(),
                actor: Some(activity.actor.clone()),
                branch,
                commit: None,
                summary,
            },
        ));
    }
    latest
}

fn select_later(current: Option<ObservedActivity>, candidate: ObservedActivity) -> ObservedActivity {
    match current {
        Some(current) if current.observed_at > candidate.observed_at => current,
        _ => candidate,
    }
}

fn branch_reflog_activity(repo: &Repo, branch: &str) -> Option<ObservedActivity> {
    let reference = format!("refs/heads/{branch}");
    let output = repo
        .output(["reflog", "show", "--date=unix", "-n", "1", "--format=%H%x1f%gd%x1f%gn%x1f%ge%x1f%gs", &reference])
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().next()?;
    let fields = line.split('\u{1f}').collect::<Vec<_>>();
    if fields.len() < 5 {
        return None;
    }
    let commit = fields[0].trim();
    let selector = fields[1].trim();
    let observed_at = selector.rsplit_once("@{")?.1.strip_suffix('}')?.parse::<i64>().ok()?;
    let actor = format_actor(fields[2].trim(), fields[3].trim());
    let summary = fields[4].trim().to_owned();
    Some(ObservedActivity {
        observed_at,
        kind: "branch_reflog".to_owned(),
        actor,
        branch: Some(branch.to_owned()),
        commit: (!commit.is_empty()).then(|| commit.to_owned()),
        summary,
    })
}

fn format_actor(name: &str, email: &str) -> Option<String> {
    match (name.is_empty(), email.is_empty()) {
        (true, true) => None,
        (true, false) => Some(email.to_owned()),
        (false, true) => Some(name.to_owned()),
        (false, false) => Some(format!("{name} <{email}>")),
    }
}

fn short_message_id(id: &str) -> &str {
    &id[..id.len().min(16)]
}
