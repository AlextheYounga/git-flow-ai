use super::model::StatusOutput;

pub(super) fn finalize(output: &mut StatusOutput, has_branch: bool) {
    add_section_attention(output, has_branch);
    output.complete = compute_complete(output, has_branch);
}

fn add_section_attention(output: &mut StatusOutput, has_branch: bool) {
    if output.branch.checkout.state == "missing" {
        output.attention("worktree_missing", "The branch worktree directory is missing".to_owned());
    }
    if output.branch.changes.state == "unavailable" && output.branch.checkout.state != "not_checked_out" {
        output.attention(
            "changes_unavailable",
            format!(
                "Working changes could not be inspected: {}",
                output.branch.changes.detail.as_deref().unwrap_or("unknown error")
            ),
        );
    }
    if output.branch.operation.state == "unavailable" && output.branch.checkout.present == Some(true) {
        output.attention(
            "operation_unavailable",
            format!(
                "In-progress operation state could not be read: {}",
                output.branch.operation.detail.as_deref().unwrap_or("unknown error")
            ),
        );
    }
    if output.messages.state == "identity_missing" {
        output.attention(
            "message_identity_missing",
            "Messages could not be checked because no routing identity is configured".to_owned(),
        );
    }
    if output.messages.state == "unavailable" {
        output.attention(
            "messages_unavailable",
            format!("Messages could not be checked: {}", output.messages.detail.as_deref().unwrap_or("unknown error")),
        );
    }
    if output.messages.trunk.state == "unavailable" {
        output.attention(
            "message_trunk_unavailable",
            format!(
                "Message trunk could not be read: {}",
                output.messages.trunk.detail.as_deref().unwrap_or("unknown error")
            ),
        );
    }
    if output.participants.state == "unavailable" {
        output.attention(
            "participants_unavailable",
            format!(
                "Local participant registrations could not be read: {}",
                output.participants.detail.as_deref().unwrap_or("unknown error")
            ),
        );
    }
    if output.worktrees.state == "unavailable" {
        output.attention(
            "worktrees_unavailable",
            format!(
                "Worktrees could not be inspected: {}",
                output.worktrees.detail.as_deref().unwrap_or("unknown error")
            ),
        );
    }
    let skill_failures = [&output.skills.global, &output.skills.local]
        .into_iter()
        .filter(|scope| scope.state == "unavailable")
        .map(|scope| {
            format!(
                "Installed skills could not be inspected at {}: {}",
                scope.path.as_deref().unwrap_or("unknown path"),
                scope.detail.as_deref().unwrap_or("unknown error")
            )
        })
        .collect::<Vec<_>>();
    for message in skill_failures {
        output.attention("skills_unavailable", message);
    }
    if has_branch && output.context.state == "unavailable" {
        output.attention(
            "context_unavailable",
            format!(
                "Branch context could not be inspected: {}",
                output.context.detail.as_deref().unwrap_or("unknown error")
            ),
        );
    }
}

fn compute_complete(output: &StatusOutput, has_branch: bool) -> bool {
    let branch_known = output.branch.checkout.state != "unavailable"
        && output.branch.changes.state != "unavailable"
        && output.branch.operation.state != "unavailable";
    branch_known
        && output.base.state != "unavailable"
        && output.upstream.state != "unavailable"
        && (!has_branch || output.context.state != "unavailable")
        && output.messages.state == "available"
        && output.messages.trunk.state != "unavailable"
        && output.participants.state == "available"
        && output.worktrees.state == "available"
        && output.skills.state == "available"
}
