use std::{fmt::Write as _, mem::take};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::chronology::format_timestamp;

use super::{
    human_coordination,
    model::{BaseSection, BranchSection, ContextSection, RelationSection, StatusOutput},
};

pub(crate) fn render_json(output: &StatusOutput) -> Result<String, String> {
    serde_json::to_string_pretty(output)
        .map(|json| format!("{json}\n"))
        .map_err(|error| format!("serialize status output: {error}"))
}

/// Human output mirrors `git status` in shape but only reports what git
/// cannot: the configured-parent relationship when git status would not
/// already convey it, flow-managed operation resume commands, the planning
/// note anchor, pending branch messages, and the repo-wide worktree and
/// participant view. Working-tree paths, upstream relations, and history
/// stay in `git status`/`git log` and in the JSON output.
pub(crate) fn render_human(output: &StatusOutput, width: Option<usize>) -> String {
    let mut text = String::new();
    render_header(&mut text, &output.branch, &output.base);
    render_warnings(&mut text, output);
    render_planning_note(&mut text, &output.context);
    human_coordination::render_messages(&mut text, &output.messages);
    human_coordination::render_worktrees(&mut text, output);
    human_coordination::render_skills(&mut text, &output.skills);
    render_quiet_line(&mut text, output);
    match width {
        Some(width) if width > 0 => wrap_lines(&text, width),
        _ => text,
    }
}

/// Wrap to a display width while preserving the leading indent of each line
/// as its hanging indent, so nested detail stays aligned in narrow tabs.
/// Words longer than the available width split at path separators where
/// possible, else between characters; nothing is dropped.
fn wrap_lines(text: &str, width: usize) -> String {
    let mut wrapped = String::new();
    for line in text.lines() {
        wrap_line(line, width, &mut wrapped);
    }
    wrapped
}

fn wrap_line(line: &str, width: usize, output: &mut String) {
    if display_width(line) <= width {
        let _ = writeln!(output, "{line}");
        return;
    }
    let indent_len = line.len() - line.trim_start_matches(' ').len();
    let raw_indent = &line[..indent_len];
    let indent = if display_width(raw_indent) < width { raw_indent } else { "" };
    let available = width - display_width(indent);
    let mut current = String::new();
    let mut current_width = 0;
    for word in line.split_whitespace() {
        let word_width = display_width(word);
        if !current.is_empty() && current_width + 1 + word_width <= available {
            current.push(' ');
            current.push_str(word);
            current_width += 1 + word_width;
            continue;
        }
        if !current.is_empty() {
            push_wrapped_line(output, indent, &current);
            current.clear();
            current_width = 0;
        }
        if word_width <= available {
            current.push_str(word);
            current_width = word_width;
        } else {
            let chunks = split_long_word(word, available);
            for chunk in &chunks[..chunks.len() - 1] {
                push_wrapped_line(output, indent, chunk);
            }
            if let Some(last) = chunks.last() {
                current.clone_from(last);
                current_width = display_width(last);
            }
        }
    }
    if !current.is_empty() {
        push_wrapped_line(output, indent, &current);
    }
}

fn push_wrapped_line(output: &mut String, indent: &str, content: &str) {
    let _ = writeln!(output, "{indent}{content}");
}

fn split_long_word(word: &str, available: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_width = 0;
    for segment in word.split_inclusive('/') {
        if display_width(segment) > available {
            for character in segment.chars() {
                let char_width = UnicodeWidthChar::width(character).unwrap_or(0);
                if !current.is_empty() && current_width + char_width > available {
                    chunks.push(take(&mut current));
                    current_width = 0;
                }
                current.push(character);
                current_width += char_width;
            }
            continue;
        }
        let segment_width = display_width(segment);
        if !current.is_empty() && current_width + segment_width > available {
            chunks.push(take(&mut current));
            current_width = 0;
        }
        current.push_str(segment);
        current_width += segment_width;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

fn render_header(text: &mut String, branch: &BranchSection, base: &BaseSection) {
    let name = branch.name.as_deref().unwrap_or("detached HEAD");
    let parent = base.parent.as_deref().filter(|parent| branch.name.as_deref() != Some(parent));
    match parent {
        Some(parent) => {
            let _ = writeln!(text, "{name} → {parent}");
        }
        None => {
            let _ = writeln!(text, "{name}");
        }
    }
}

fn render_warnings(text: &mut String, output: &StatusOutput) {
    for item in &output.attention {
        let _ = writeln!(text, "⚠ {}", item.message);
    }
    render_operation(text, &output.branch);
    render_base_warning(text, output);
    if output.branch.name.is_some() && output.upstream.state == "unavailable" {
        let _ =
            writeln!(text, "⚠ upstream unavailable: {}", output.upstream.detail.as_deref().unwrap_or("unknown error"));
    }
    render_checkout_note(text, &output.branch);
    if output.context.note.state == "unavailable" {
        let _ = writeln!(
            text,
            "⚠ planning note unavailable: {}",
            output.context.note.detail.as_deref().unwrap_or("unknown error")
        );
    }
}

/// Only flow-managed operations (update/integrate/finish) are shown: plain
/// Git operations are already reported by `git status`, while only git-flow
/// state knows the exact continue/abort commands.
fn render_operation(text: &mut String, branch: &BranchSection) {
    if branch.operation.state != "in_progress"
        || (branch.operation.continue_command.is_none() && branch.operation.abort_command.is_none())
    {
        return;
    }
    let action = branch.operation.action.as_deref().or(branch.operation.git_operation.as_deref()).unwrap_or("git");
    let mut detail = Vec::new();
    if let Some(step) = branch.operation.step.as_deref() {
        detail.push(format!("step {step}"));
    }
    if let Some(target) = branch.operation.target_branch.as_deref() {
        detail.push(format!("→ {target}"));
    }
    let suffix = if detail.is_empty() { String::new() } else { format!(" ({})", detail.join(" ")) };
    let _ = writeln!(text, "⚠ {action} in progress{suffix}");
    let mut commands = Vec::new();
    if let Some(cont) = branch.operation.continue_command.as_deref() {
        commands.push(format!("continue: {cont}"));
    }
    if let Some(abort) = branch.operation.abort_command.as_deref() {
        commands.push(format!("abort: {abort}"));
    }
    let _ = writeln!(text, "  {}", commands.join(" · "));
}

/// The configured parent is git-flow knowledge `git status` does not have,
/// unless the tracking branch happens to be the parent's remote. Show the
/// relationship when it needs action (behind/diverged/missing) or when no
/// configured upstream would convey an ahead/up-to-date state.
fn render_base_warning(text: &mut String, output: &StatusOutput) {
    let base = &output.base;
    if base.state == "configured"
        && let Some(detail) = base.detail.as_deref()
    {
        let _ = writeln!(text, "⚠ {detail}");
    }
    match base.state.as_str() {
        "configured" => {
            let Some(relation) = &base.local else {
                return;
            };
            let phrase = relation_phrase(relation);
            match relation.state.as_str() {
                "diverged" | "behind" => {
                    let _ = writeln!(text, "⚠ {phrase} — sync: git flow update");
                }
                "ahead" | "identical" => {
                    if output.upstream.state != "configured" {
                        let _ = writeln!(text, "{phrase}");
                    }
                }
                _ => {
                    let _ = writeln!(text, "⚠ {phrase}");
                }
            }
        }
        "missing_parent" => {
            let _ = writeln!(text, "⚠ configured parent {} is missing locally", base.parent.as_deref().unwrap_or("?"));
        }
        "root" => {}
        _ => {
            let _ = writeln!(
                text,
                "⚠ base unavailable: {}",
                base.detail.as_deref().unwrap_or("branch has no configured parent")
            );
        }
    }
}

fn relation_phrase(relation: &RelationSection) -> String {
    let raw = relation.reference.as_deref().unwrap_or("reference");
    let reference = raw.strip_prefix("refs/heads/").or_else(|| raw.strip_prefix("refs/remotes/")).unwrap_or(raw);
    let ahead = relation.ahead.unwrap_or_default();
    let behind = relation.behind.unwrap_or_default();
    match relation.state.as_str() {
        "identical" => format!("up to date with {reference}"),
        "ahead" => format!("{ahead} ahead of {reference}"),
        "behind" => format!("{behind} behind {reference}"),
        "diverged" => format!("diverged from {reference}: {ahead} ahead, {behind} behind"),
        "unrelated" => format!("unrelated history with {reference}"),
        "missing_ref" => format!("reference not found: {reference}"),
        _ => format!("unavailable for {reference}: {}", relation.detail.as_deref().unwrap_or("unknown error")),
    }
}

fn render_checkout_note(text: &mut String, branch: &BranchSection) {
    let checkout = &branch.checkout;
    match checkout.state.as_str() {
        "other_worktree" => {
            let _ = writeln!(text, "checked out at {} (other worktree)", checkout.path.as_deref().unwrap_or("?"));
        }
        "not_checked_out" => {
            let _ = writeln!(text, "not checked out in any worktree");
        }
        "missing" => {
            let _ = writeln!(text, "⚠ worktree missing: {}", checkout.path.as_deref().unwrap_or("?"));
        }
        "unavailable" => {
            let _ = writeln!(text, "⚠ checkout unavailable: {}", checkout.detail.as_deref().unwrap_or("unknown error"));
        }
        _ => {}
    }
}

fn render_planning_note(text: &mut String, context: &ContextSection) {
    if context.state != "available" || context.note.state != "present" {
        return;
    }
    let anchor = context.anchor.as_deref().map_or("none", short_id);
    let mut suffix = String::new();
    if let Some(updated) = context.note.updated_at {
        suffix.push_str(&format!(" (updated {}", format_timestamp(updated)));
        if context.note.truncated {
            suffix.push_str(&format!("; truncated, {} chars total", context.note.total_chars));
        }
        suffix.push(')');
    } else if context.note.truncated {
        suffix.push_str(&format!(" (truncated; {} chars total)", context.note.total_chars));
    }
    let _ = writeln!(text, "\nPlanning note: {anchor}{suffix}");
}

/// Facts that are merely empty, rather than unavailable, collapse into one
/// closing sentence so they neither disappear nor compete with warnings.
fn render_quiet_line(text: &mut String, output: &StatusOutput) {
    let mut clauses: Vec<&str> = Vec::new();
    let note_absent = matches!(output.context.note.state.as_str(), "absent" | "no_anchor");
    if output.context.state == "available" && note_absent {
        clauses.push("no planning note yet");
    }
    if output.messages.state == "available" && output.messages.pending.total == 0 {
        clauses.push("no pending messages");
    }
    if output.participants.state == "available" && output.participants.total == 0 {
        clauses.push("no participants registered");
    }
    if clauses.is_empty() {
        return;
    }
    let joined = clauses.join(" · ");
    let mut chars = joined.chars();
    let sentence = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => joined,
    };
    let _ = writeln!(text, "\n{sentence}.");
}

pub(super) fn short_id(id: &str) -> &str {
    id.get(..id.len().min(7)).unwrap_or(id)
}

pub(super) fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let kept = text.chars().take(max_chars.saturating_sub(1)).collect::<String>();
    let kept = match kept.rfind(' ') {
        Some(pos) if pos > kept.len() / 2 => kept[..pos].to_owned(),
        _ => kept,
    };
    format!("{kept}…")
}
