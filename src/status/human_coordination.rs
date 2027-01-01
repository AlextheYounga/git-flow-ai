use std::fmt::Write as _;

use crate::chronology::format_timestamp;

use super::{
    model::{MessagesSection, ParticipantEntry, SkillScopeSection, SkillsSection, StatusOutput, WorktreeEntry},
    render::truncate,
};

/// Pending branch messages are git-flow-only information that `git status`
/// cannot show. An empty inbox is left to the caller's closing quiet line.
pub(super) fn render_messages(text: &mut String, messages: &MessagesSection) {
    match messages.state.as_str() {
        "available" if messages.pending.total == 0 => {}
        "available" => {
            let _ = writeln!(text, "\nMessages ({} pending):", messages.pending.total);
            for message in &messages.pending.entries {
                let _ = writeln!(text, "  {} · {}", message.from, format_timestamp(message.created_at));
                for line in message.body.lines() {
                    let _ = writeln!(text, "    {line}");
                }
                if message.body_truncated {
                    let _ = writeln!(text, "    … message truncated");
                }
                let _ = writeln!(text, "    Reply: git flow messages reply {} \"...\"", short_message_id(&message.id));
            }
            if messages.pending.truncated {
                let omitted = messages.pending.total.saturating_sub(messages.pending.returned);
                let _ = writeln!(text, "  … {omitted} more pending messages");
            }
        }
        _ => {
            let _ = writeln!(text, "\nMessages unavailable: {}", messages.detail.as_deref().unwrap_or("unknown error"));
        }
    }
}

fn short_message_id(id: &str) -> &str {
    &id[..id.len().min(16)]
}

/// One repo-wide view of parallel work: every observed worktree with its
/// diff summary versus HEAD (`⇣files +adds -dels`, `?` when untracked files
/// exist, nothing but `clean` when untouched), its latest commit, and the
/// participants reported there nested underneath. Participants with no
/// matching worktree follow as single lines. The inspected branch's own
/// worktree omits its last-commit facts, which its branch context already
/// conveys through other commands.
pub(super) fn render_worktrees(text: &mut String, output: &StatusOutput) {
    let worktrees = &output.worktrees;
    if worktrees.state != "available" {
        let _ = writeln!(text, "\nWorktrees unavailable: {}", worktrees.detail.as_deref().unwrap_or("unknown error"));
        return;
    }
    let branch = &output.branch;
    let own_path = branch.checkout.path.as_deref();
    let entries = ordered_worktrees(worktrees, own_path);
    let orphans =
        output.participants.entries.iter().filter(|participant| !is_nested(participant, &entries)).collect::<Vec<_>>();
    if !worth_showing(&entries, own_path, &orphans) {
        return;
    }
    let _ = writeln!(text, "\nWorktrees:");
    for entry in &entries {
        render_worktree(text, entry, output);
    }
    for participant in &orphans {
        render_orphan_participant(text, participant);
    }
    if output.participants.state != "available" {
        let _ = writeln!(
            text,
            "  participants unavailable: {}",
            output.participants.detail.as_deref().unwrap_or("unknown error")
        );
    }
    if worktrees.truncated {
        let omitted = worktrees.total.saturating_sub(worktrees.returned);
        let _ = writeln!(text, "  … {omitted} more worktrees");
    }
}

fn is_nested(participant: &ParticipantEntry, entries: &[&WorktreeEntry]) -> bool {
    entries.iter().any(|entry| entry.reported_participant_ids.contains(&participant.id))
}

fn ordered_worktrees<'a>(
    worktrees: &'a super::model::WorktreesSection,
    own_path: Option<&str>,
) -> Vec<&'a WorktreeEntry> {
    let mut entries: Vec<&WorktreeEntry> = worktrees.entries.iter().collect();
    entries.sort_by_key(|entry| own_path.is_none_or(|path| entry.path != path));
    entries
}

fn worth_showing(entries: &[&WorktreeEntry], own_path: Option<&str>, orphans: &[&ParticipantEntry]) -> bool {
    if !orphans.is_empty() || entries.len() != 1 {
        return true;
    }
    let only = entries[0];
    let is_own = own_path == Some(only.path.as_str());
    let dirty = only.diff_stat.as_ref().is_some_and(|stat| stat.files > 0)
        || only.untracked_files.is_some_and(|count| count > 0);
    !is_own || dirty || !only.reported_participant_ids.is_empty() || only.detail.is_some()
}

fn render_worktree(text: &mut String, entry: &WorktreeEntry, output: &StatusOutput) {
    let branch = &output.branch;
    let is_own = branch.checkout.path.as_deref() == Some(entry.path.as_str());
    let is_current = is_own && branch.checkout.state == "current";
    let marker = if is_current { "*" } else { " " };
    let label = entry.branch.as_deref().unwrap_or(entry.path.as_str());
    let suffix = if is_current {
        " (this checkout)"
    } else if is_own {
        " (inspected branch)"
    } else if entry.main {
        " (main worktree)"
    } else {
        ""
    };
    let changes = changes_segment(entry);
    let commit = if is_own {
        String::new()
    } else {
        match (entry.last_commit_at, entry.last_commit_subject.as_deref()) {
            (Some(at), Some(subject)) => format!(" · {} · {}", format_timestamp(at), truncate(subject, 60)),
            _ => String::new(),
        }
    };
    let _ = writeln!(text, "{marker} {label}{suffix} · {changes}{commit}");
    for participant_id in &entry.reported_participant_ids {
        if let Some(participant) =
            output.participants.entries.iter().find(|participant| &participant.id == participant_id)
        {
            render_participant(text, participant);
        }
    }
    let own_identity = output.messages.identity.as_deref();
    if let Some(identity) = entry.message_identity.as_deref()
        && Some(identity) != own_identity
    {
        let _ = writeln!(text, "      message identity: {identity}");
    }
}

fn changes_segment(entry: &WorktreeEntry) -> String {
    let untracked = entry.untracked_files.is_some_and(|count| count > 0);
    let Some(stat) = entry.diff_stat.as_ref() else {
        return entry.detail.clone().unwrap_or_else(|| "changes unavailable".to_owned());
    };
    if stat.files > 0 {
        let marker = if untracked { " ?" } else { "" };
        return format!("⇣{} +{} -{}{marker}", stat.files, stat.insertions, stat.deletions);
    }
    if untracked {
        return "untracked".to_owned();
    }
    "clean".to_owned()
}

fn render_participant(text: &mut String, participant: &ParticipantEntry) {
    let label = participant_label(participant);
    let contact = participant
        .identity
        .as_deref()
        .filter(|identity| !label.eq_ignore_ascii_case(identity))
        .map_or_default(|identity| format!(" · contact: {identity}"));
    let task = if participant.task.is_empty() { String::new() } else { format!(" — {}", participant.task) };
    let model = participant
        .model
        .as_deref()
        .map_or_else(|| " · model: not reported".to_owned(), |model| format!(" · model: {model}"));
    let _ = writeln!(text, "      {label}{task}{model}{contact}");
    if let Some(activity) = participant.last_observed_activity.as_ref() {
        let _ = writeln!(text, "        last observed activity: {}", truncate(&activity.describe(), 120));
    }
}

fn render_orphan_participant(text: &mut String, participant: &ParticipantEntry) {
    let label = participant_label(participant);
    let reported = participant.locations.first().map_or_default(|location| {
        let whereabouts = location.branch.as_deref().unwrap_or(&location.path);
        format!(" · reported on {whereabouts}")
    });
    let task = if participant.task.is_empty() { String::new() } else { format!(" — {}", participant.task) };
    let model = participant
        .model
        .as_deref()
        .map_or_else(|| " · model: not reported".to_owned(), |model| format!(" · model: {model}"));
    let _ = writeln!(text, "  participant: {label}{task}{model}{reported}");
}

fn participant_label(participant: &ParticipantEntry) -> String {
    participant.name.clone().or_else(|| participant.identity.clone()).unwrap_or_else(|| participant.id.clone())
}

/// Skill state is ambient setup, not branch information: it prints only when
/// something is actually wrong (unavailable inspection, differing content, or
/// a partially installed scope), never for the normal current/missing mix.
pub(super) fn render_skills(text: &mut String, skills: &SkillsSection) {
    let notable =
        [&skills.global, &skills.local].into_iter().any(|scope| scope.state != "available" || scope_notable(scope));
    if !notable {
        return;
    }
    let global = skill_scope_summary(&skills.global);
    let local = skill_scope_summary(&skills.local);
    let _ = writeln!(text, "\nSkills: global {global} · local {local}");
}

fn scope_notable(scope: &SkillScopeSection) -> bool {
    let mixed = scope.skills.first().is_some_and(|first| scope.skills.iter().any(|skill| skill.status != first.status));
    mixed || scope.skills.iter().any(|skill| skill.status == "differs")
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
