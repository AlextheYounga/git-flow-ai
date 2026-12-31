use clap::{Arg, ArgAction, Command};

pub(super) fn command(branch_type: &str) -> Command {
    build_command(format!("Finish a {branch_type} branch"), true)
}

pub(super) fn shorthand_command() -> Command {
    build_command("Finish the current topic branch".to_owned(), false)
}

fn build_command(about: String, include_name: bool) -> Command {
    let command = Command::new("finish").about(about);
    let command = if include_name {
        command.arg(
            Arg::new("name")
                .index(1)
                .value_name("NAME")
                .help("Branch name (defaults to the current branch)"),
        )
    } else {
        command
    };

    command
        .arg(
            Arg::new("continue")
                .short('c')
                .long("continue")
                .action(ArgAction::SetTrue)
                .help("Continue after resolving finish conflicts"),
        )
        .arg(
            Arg::new("abort")
                .short('a')
                .long("abort")
                .action(ArgAction::SetTrue)
                .help("Abort the in-progress finish"),
        )
        .arg(
            Arg::new("force")
                .short('f')
                .long("force")
                .action(ArgAction::SetTrue)
                .help("Allow finishing a non-standard branch name"),
        )
        .arg(
            Arg::new("tag")
                .long("tag")
                .action(ArgAction::SetTrue)
                .help("Create a tag for the finished branch"),
        )
        .arg(
            Arg::new("notag")
                .short('n')
                .long("notag")
                .action(ArgAction::SetTrue)
                .help("Do not create a tag"),
        )
        .arg(
            Arg::new("sign")
                .short('s')
                .long("sign")
                .action(ArgAction::SetTrue)
                .help("Sign the tag cryptographically"),
        )
        .arg(
            Arg::new("no-sign")
                .long("no-sign")
                .action(ArgAction::SetTrue)
                .help("Do not sign the tag"),
        )
        .arg(
            Arg::new("signing-key")
                .short('u')
                .long("signingkey")
                .value_name("KEY")
                .help("Use this GPG key to sign the tag"),
        )
        .arg(
            Arg::new("message")
                .short('m')
                .long("message")
                .value_name("MESSAGE")
                .help("Use this annotated-tag message"),
        )
        .arg(
            Arg::new("message-file")
                .long("messagefile")
                .value_name("FILE")
                .help("Read the annotated-tag message from this file"),
        )
        .arg(
            Arg::new("tag-name")
                .short('T')
                .long("tagname")
                .value_name("NAME")
                .help("Use this tag name instead of the configured default"),
        )
        .arg(
            Arg::new("keep")
                .short('k')
                .long("keep")
                .action(ArgAction::SetTrue)
                .help("Keep the local and remote branch after finishing"),
        )
        .arg(
            Arg::new("no-keep")
                .long("no-keep")
                .action(ArgAction::SetTrue)
                .help("Delete the branch after finishing"),
        )
        .arg(
            Arg::new("keep-remote")
                .long("keepremote")
                .action(ArgAction::SetTrue)
                .help("Keep the remote branch after finishing"),
        )
        .arg(
            Arg::new("no-keep-remote")
                .long("no-keepremote")
                .action(ArgAction::SetTrue)
                .help("Delete the remote branch after finishing"),
        )
        .arg(
            Arg::new("keep-local")
                .long("keeplocal")
                .action(ArgAction::SetTrue)
                .help("Keep the local branch after finishing"),
        )
        .arg(
            Arg::new("no-keep-local")
                .long("no-keeplocal")
                .action(ArgAction::SetTrue)
                .help("Delete the local branch after finishing"),
        )
        .arg(
            Arg::new("keep-worktree")
                .long("keep-worktree")
                .action(ArgAction::SetTrue)
                .help("Keep the branch's worktree by detaching it"),
        )
        .arg(
            Arg::new("force-worktree")
                .short('W')
                .long("force-worktree")
                .action(ArgAction::SetTrue)
                .help("Remove a managed worktree even with uncommitted or untracked changes"),
        )
        .arg(
            Arg::new("rebase")
                .short('r')
                .long("rebase")
                .action(ArgAction::SetTrue)
                .help("Rebase the topic branch before merging"),
        )
        .arg(
            Arg::new("no-rebase")
                .long("no-rebase")
                .action(ArgAction::SetTrue)
                .help("Use the configured strategy instead of rebasing"),
        )
        .arg(
            Arg::new("preserve-merges")
                .short('p')
                .long("preserve-merges")
                .action(ArgAction::SetTrue)
                .help("Preserve merge commits while rebasing"),
        )
        .arg(
            Arg::new("no-preserve-merges")
                .long("no-preserve-merges")
                .action(ArgAction::SetTrue)
                .help("Flatten merge commits while rebasing"),
        )
        .arg(
            Arg::new("no-ff")
                .long("no-ff")
                .action(ArgAction::SetTrue)
                .help("Create a merge commit even when a fast-forward is possible"),
        )
        .arg(
            Arg::new("ff")
                .long("ff")
                .action(ArgAction::SetTrue)
                .help("Allow a fast-forward merge when possible"),
        )
        .arg(
            Arg::new("ff-only")
                .long("ff-only")
                .action(ArgAction::SetTrue)
                .help("Require integration to fast-forward"),
        )
        .arg(
            Arg::new("squash")
                .short('S')
                .long("squash")
                .action(ArgAction::SetTrue)
                .help("Squash all topic commits into one commit"),
        )
        .arg(
            Arg::new("no-squash")
                .long("no-squash")
                .action(ArgAction::SetTrue)
                .help("Keep topic commits separate"),
        )
        .arg(
            Arg::new("squash-message")
                .long("squash-message")
                .value_name("MESSAGE")
                .help("Use this message for the squash commit"),
        )
        .arg(
            Arg::new("merge-message")
                .short('M')
                .long("merge-message")
                .value_name("MESSAGE")
                .help("Use this message for the parent merge commit"),
        )
        .arg(
            Arg::new("update-message")
                .long("update-message")
                .value_name("MESSAGE")
                .help("Use this message for auto-updated child branches"),
        )
        .arg(
            Arg::new("fetch")
                .long("fetch")
                .action(ArgAction::SetTrue)
                .help("Fetch from the remote before finishing"),
        )
        .arg(
            Arg::new("no-fetch")
                .long("no-fetch")
                .action(ArgAction::SetTrue)
                .help("Do not fetch before finishing"),
        )
        .arg(
            Arg::new("push")
                .long("push")
                .action(ArgAction::SetTrue)
                .conflicts_with("no-push")
                .help("Push the parent and updated child branches after finishing"),
        )
        .arg(
            Arg::new("no-push")
                .long("no-push")
                .action(ArgAction::SetTrue)
                .help("Do not push branches after finishing"),
        )
        .arg(
            Arg::new("pushtag")
                .long("pushtag")
                .action(ArgAction::SetTrue)
                .conflicts_with("no-pushtag")
                .help("Push the created tag after finishing"),
        )
        .arg(
            Arg::new("no-pushtag")
                .long("no-pushtag")
                .action(ArgAction::SetTrue)
                .help("Do not push the created tag after finishing"),
        )
}
