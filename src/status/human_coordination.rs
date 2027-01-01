use std::fmt::Write as _;

use crate::chronology::format_timestamp;

use super::{
    model::{
        MessagesSection, ParticipantEntry, ParticipantsSection, SkillScopeSection, SkillsSection, WorktreesSection,
    },
    render::short_id,
};

pub(super) fn render_messages(text: &mut String, messages: &MessagesSection) {
    match messages.state.as_str() {
        "available" => {
            let branch = messages.branch.as_deref().unwrap_or("detached");
            match (messages.identity.as_deref(), messages.identity_source.as_deref()) {
                (Some(identity), Some(source)) => {
                    let _ = writeln!(text, "\nMessages  identity {identity} ({source}) · branch {branch}");
                }
                _ => {
                    let _ = writeln!(text, "\nMessages  branch {branch} (identity not configured)");
                }
            }
            if messages.pending.total == 0 {
                let _ = writeln!(text, "          no pending messages");
            } else {
                let _ = writeln!(text, "          {} pending", messages.pending.total);
                for message in &messages.pending.entries {
                    let scope = if message.external { "external" } else { "local" };
                    let _ = writeln!(
                        text,
                        "            * {} from {} [{}] on commit {} at {}",
                        short_message_id(&message.id),
                        message.from,
                        scope,
                        short_id(&message.commit),
                        format_timestamp(message.created_at)
                    );
                    for line in message.body.lines() {
                        let _ = writeln!(text, "              {line}");
                    }
                    if message.body_truncated {
                        let _ = writeln!(text, "              … message truncated");
                    }
                }
                if messages.pending.truncated {
                    let omitted = messages.pending.total.saturating_sub(messages.pending.returned);
                    let _ = writeln!(text, "            … {omitted} more pending messages");
                }
            }
        }
        _ => {
            let _ =
                writeln!(text, "\nMessages  unavailable: {}", messages.detail.as_deref().unwrap_or("unknown error"));
        }
    }
}

fn short_message_id(id: &str) -> &str {
    &id[..id.len().min(16)]
}

pub(super) fn render_participants(text: &mut String, participants: &ParticipantsSection) {
    if participants.state != "available" {
        let _ =
            writeln!(text, "\nParticipants unavailable: {}", participants.detail.as_deref().unwrap_or("unknown error"));
        return;
    }
    if participants.total == 0 {
        let _ = writeln!(text, "\nParticipants none registered locally");
        return;
    }
    let _ = writeln!(text, "\nParticipants (last reported, local to this clone)");
    for participant in &participants.entries {
        let label = participant_label(participant);
        let contact = participant
            .identity
            .as_deref()
            .filter(|identity| !label.eq_ignore_ascii_case(identity))
            .map_or_default(|identity| format!(" · contact: {identity}"));
        let model = participant
            .model
            .as_deref()
            .map_or_else(|| " · model: not reported".to_owned(), |model| format!(" · model: {model}"));
        let _ = writeln!(text, "  {label}{contact}{model}");
        let _ = writeln!(text, "    task: {}", participant.task);
        if !participant.locations.is_empty() {
            let locations = participant
                .locations
                .iter()
                .map(|location| match location.branch.as_deref() {
                    Some(branch) => format!("{} [{branch}]", location.path),
                    None => location.path.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(text, "    reported: {locations}");
        }
        if let Some(activity) = participant.last_observed_activity.as_ref() {
            let _ = writeln!(text, "    last observed activity: {}", activity.describe());
        }
        let _ = writeln!(text, "    updated: {}", format_timestamp(participant.updated_at));
    }
    if participants.truncated {
        let omitted = participants.total.saturating_sub(participants.returned);
        let _ = writeln!(text, "  … {omitted} more participants");
    }
}

fn participant_label(participant: &ParticipantEntry) -> String {
    participant.name.clone().or_else(|| participant.identity.clone()).unwrap_or_else(|| participant.id.clone())
}

pub(super) fn render_worktrees(text: &mut String, worktrees: &WorktreesSection, participants: &ParticipantsSection) {
    if worktrees.state != "available" {
        let _ = writeln!(text, "\nWorktrees unavailable: {}", worktrees.detail.as_deref().unwrap_or("unknown error"));
        return;
    }
    let _ = writeln!(text, "\nWorktrees (observed now)");
    for entry in &worktrees.entries {
        let branch = entry.branch.as_deref().unwrap_or("(detached)");
        let markers = [entry.main.then_some("main"), entry.detached.then_some("detached")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let marker = if markers.is_empty() { String::new() } else { format!(" ({})", markers.join(", ")) };
        let changes = entry.changed_files.map_or_else(
            || entry.detail.clone().unwrap_or_else(|| "changes unavailable".to_owned()),
            |count| if count == 0 { "clean".to_owned() } else { format!("{count} changed") },
        );
        let commit = match (entry.last_commit_at, entry.last_commit_subject.as_deref()) {
            (Some(at), Some(subject)) => format!(" · last commit at {}: {subject}", format_timestamp(at)),
            _ => String::new(),
        };
        let _ = writeln!(text, "  {} [{branch}]{marker} {changes}{commit}", entry.path);
        if let Some(identity) = entry.message_identity.as_deref() {
            let _ = writeln!(text, "      message identity: {identity}");
        }
        if !entry.reported_participant_ids.is_empty() {
            let labels = entry
                .reported_participant_ids
                .iter()
                .filter_map(|id| participants.entries.iter().find(|participant| participant.id == *id))
                .map(participant_label)
                .collect::<Vec<_>>();
            if !labels.is_empty() {
                let _ = writeln!(text, "      reported there: {}", labels.join(", "));
            }
        }
    }
    if worktrees.truncated {
        let omitted = worktrees.total.saturating_sub(worktrees.returned);
        let _ = writeln!(text, "  … {omitted} more worktrees");
    }
}

pub(super) fn render_skills(text: &mut String, skills: &SkillsSection) {
    let global = skill_scope_summary(&skills.global);
    let local = skill_scope_summary(&skills.local);
    let _ = writeln!(text, "\nSkills    global: {global} · local: {local}");
}

fn skill_scope_summary(scope: &SkillScopeSection) -> String {
    if scope.state != "available" {
        return format!("unavailable ({})", scope.detail.as_deref().unwrap_or("unknown error"));
    }
    if scope.skills.iter().all(|skill| skill.status == "up_to_date") {
        return "current".to_owned();
    }
    if scope.skills.iter().all(|skill| skill.status == "missing") {
        return "none installed".to_owned();
    }
    scope
        .skills
        .iter()
        .map(|skill| match skill.status.as_str() {
            "up_to_date" => format!("{} current", skill.name),
            "differs" => format!("{} differs", skill.name),
            _ => format!("{} missing", skill.name),
        })
        .collect::<Vec<_>>()
        .join(", ")
}
