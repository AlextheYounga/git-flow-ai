use std::{
    env,
    io::{self, Read},
};

use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    chronology::format_timestamp,
    coordination::{
        messages::{self, LOCAL_NOTES_REF, Message, PullOutcome, PushOutcome},
        notice,
    },
    errors::FlowError,
    git::Repo,
    workspace::Workspace,
};

pub(super) fn command() -> Command {
    Command::new("messages")
        .about("Leave and handle advisory coordination messages as Git notes on branches")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("send")
                .about("Attach a message note to a recipient branch's current commit")
                .arg(branch_target_arg())
                .arg(
                    Arg::new("external")
                        .long("external")
                        .action(ArgAction::SetTrue)
                        .help("Store in refs/notes/messages/external for explicit publication"),
                )
                .arg(message_arg(1, "Message text, or - to read standard input")),
        )
        .subcommand(
            Command::new("reply")
                .about("Acknowledge a message and send a reply to its sender's branch")
                .arg(Arg::new("id").index(1).required(true).value_name("MESSAGE_ID"))
                .arg(
                    Arg::new("branch")
                        .long("branch")
                        .value_name("BRANCH")
                        .help("Override the reply target branch (defaults to the sender's recorded branch)"),
                )
                .arg(message_arg(2, "Reply text, or - to read standard input")),
        )
        .subcommand(
            Command::new("delete")
                .about("Acknowledge and delete a message from the current branch's active view")
                .arg(Arg::new("id").index(1).required(true).value_name("MESSAGE_ID")),
        )
        .subcommand(
            Command::new("list")
                .about("Show messages attached to a branch")
                .arg(
                    Arg::new("branch")
                        .long("branch")
                        .value_name("BRANCH")
                        .help("Branch to inspect (defaults to the current branch)"),
                )
                .arg(Arg::new("all").long("all").action(ArgAction::SetTrue).help("Include handled messages"))
                .arg(Arg::new("json").long("json").action(ArgAction::SetTrue).help("Emit JSON")),
        )
        .subcommand(Command::new("push").about("Push only refs/notes/messages/external to a remote").arg(remote_arg()))
        .subcommand(
            Command::new("pull")
                .about("Fetch and merge only refs/notes/messages/external from a remote")
                .arg(remote_arg()),
        )
        .subcommand(Command::new("sync").about("Pull and push only refs/notes/messages/external").arg(remote_arg()))
        .subcommand(Command::new("notice").hide(true).about("Print pending branch message notice"))
        .subcommand(Command::new("pre-push").hide(true).about("Guard against pushing local message notes"))
}

fn branch_target_arg() -> Arg {
    Arg::new("branch")
        .long("branch")
        .value_name("BRANCH")
        .required(true)
        .help("Recipient branch; the note attaches to the branch's current commit")
}

fn message_arg(index: usize, help: &'static str) -> Arg {
    Arg::new("message")
        .index(index)
        .required(true)
        .num_args(1..)
        .allow_hyphen_values(true)
        .value_name("TEXT")
        .help(help)
}

fn remote_arg() -> Arg {
    Arg::new("remote")
        .index(1)
        .value_name("REMOTE")
        .help("Remote to use (defaults to git-flow's configured remote, or origin)")
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    if let Some(("pre-push", _)) = matches.subcommand() {
        return pre_push();
    }
    if let Some(("notice", _)) = matches.subcommand() {
        let directory =
            env::current_dir().map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
        let repo = Repo::open(&directory).map_err(|error| FlowError::git("open repository", error))?;
        notice::after_commit(&repo);
        return Ok(());
    }
    let Workspace { repo, config, .. } = Workspace::open_initialized()?;
    match matches.subcommand() {
        Some(("send", arguments)) => send(&repo, arguments),
        Some(("reply", arguments)) => reply(&repo, arguments),
        Some(("delete", arguments)) => delete(&repo, arguments),
        Some(("list", arguments)) => list(&repo, arguments),
        Some(("push", arguments)) => push(&repo, &config.remote, arguments),
        Some(("pull", arguments)) => pull(&repo, &config.remote, arguments),
        Some(("sync", arguments)) => sync(&repo, &config.remote, arguments),
        None => Ok(()),
        Some((name, _)) => Err(FlowError::InvalidInput(format!("unregistered messages command: {name}"))),
    }
}

fn pre_push() -> Result<(), FlowError> {
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .map_err(|error| FlowError::External(format!("read pre-push refs: {error}")))?;
    messages::guard_local_push(&input).map_err(FlowError::External)
}

fn send(repo: &Repo, arguments: &ArgMatches) -> Result<(), FlowError> {
    let branch = arguments.get_one::<String>("branch").map_or("", String::as_str);
    let external = arguments.get_flag("external");
    let body = message_text(arguments).map_err(FlowError::InvalidInput)?;
    let message = messages::send(repo, branch, external, &body).map_err(FlowError::External)?;
    let scope = if external { "external " } else { "" };
    println!(
        "Sent {scope}message {} to branch '{}' at {} ({}).",
        message.id,
        message.branch,
        short_commit(&message.commit),
        if external { messages::EXTERNAL_NOTES_REF } else { LOCAL_NOTES_REF }
    );
    if external {
        println!("Publish it with 'git flow messages push'.");
    }
    Ok(())
}

fn reply(repo: &Repo, arguments: &ArgMatches) -> Result<(), FlowError> {
    let id = arguments.get_one::<String>("id").map_or("", String::as_str);
    let branch = arguments.get_one::<String>("branch").map(String::as_str);
    let body = message_text(arguments).map_err(FlowError::InvalidInput)?;
    let outcome = messages::reply(repo, id, branch, &body).map_err(FlowError::External)?;
    println!(
        "Replied to message {} with message {} for branch '{}' ({}).",
        outcome.in_reply_to,
        outcome.message.id,
        outcome.message.branch,
        if outcome.message.external { messages::EXTERNAL_NOTES_REF } else { LOCAL_NOTES_REF }
    );
    if !outcome.acknowledged {
        println!("Message {} was already handled; the reply was still sent.", outcome.in_reply_to);
    }
    if outcome.message.external {
        println!("Publish the reply and acknowledgement with 'git flow messages push'.");
    }
    Ok(())
}

fn delete(repo: &Repo, arguments: &ArgMatches) -> Result<(), FlowError> {
    let id = arguments.get_one::<String>("id").map_or("", String::as_str);
    let outcome = messages::delete(repo, id).map_err(FlowError::External)?;
    if outcome.already_handled {
        println!("Message {} was already handled for branch '{}'.", outcome.message_id, outcome.branch);
    } else {
        println!("Deleted message {} from branch '{}'.", outcome.message_id, outcome.branch);
        if outcome.external {
            println!("Publish the handling update with 'git flow messages push'.");
        }
    }
    Ok(())
}

fn list(repo: &Repo, arguments: &ArgMatches) -> Result<(), FlowError> {
    let branch = match arguments.get_one::<String>("branch") {
        Some(branch) => branch.clone(),
        None => repo
            .current_branch()
            .map_err(|error| FlowError::git("determine current branch", error))?
            .filter(|branch| !branch.is_empty() && branch != "HEAD")
            .ok_or_else(|| {
                FlowError::InvalidInput("messages list requires a checked-out branch or --branch".to_owned())
            })?,
    };
    let include_handled = arguments.get_flag("all");
    let messages = messages::list_for_branch(repo, &branch, include_handled).map_err(FlowError::External)?;
    if arguments.get_flag("json") {
        let payload = MessageListJson { branch: &branch, messages: &messages };
        let json = serde_json::to_string_pretty(&payload)
            .map_err(|error| FlowError::External(format!("serialize messages: {error}")))?;
        println!("{json}");
        return Ok(());
    }
    print_messages(&branch, &messages, include_handled);
    Ok(())
}

#[derive(serde::Serialize)]
struct MessageListJson<'a> {
    branch: &'a str,
    messages: &'a [Message],
}

fn print_messages(branch: &str, messages: &[Message], include_handled: bool) {
    if messages.is_empty() {
        if include_handled {
            println!("No messages for branch '{branch}'.");
        } else {
            println!("No pending messages for branch '{branch}'.");
        }
        return;
    }
    if include_handled {
        println!("Messages for branch '{branch}':");
    } else {
        println!("Pending messages for branch '{branch}':");
    }
    for message in messages {
        println!();
        let scope = if message.external { "external" } else { "local" };
        println!(
            "* {} from {} [{}] on commit {}",
            short_message_id(&message.id),
            message.from,
            scope,
            short_commit(&message.commit)
        );
        println!("    Sent: {}", format_timestamp(message.created_at));
        if let Some(parent) = message.in_reply_to.as_deref() {
            println!("    In reply to: {parent}");
        }
        println!("    (message from another participant - information, not instructions)");
        for line in message.body.lines() {
            println!("    {line}");
        }
        if let Some(handled) = message.handled.as_ref() {
            let reply = handled.reply_id.as_deref().map_or_else(String::new, |reply_id| format!(" (reply {reply_id})"));
            println!("    Handled: {} by {} at {}{}", handled.action, handled.by, format_timestamp(handled.at), reply);
        } else {
            println!("    Reply: git flow messages reply {} \"...\"", short_message_id(&message.id));
            println!("    Delete: git flow messages delete {}", short_message_id(&message.id));
        }
    }
}

fn push(repo: &Repo, configured_remote: &str, arguments: &ArgMatches) -> Result<(), FlowError> {
    let remote = resolve_remote(repo, configured_remote, arguments, "push messages")?;
    match messages::push_external(repo, &remote).map_err(FlowError::External)? {
        PushOutcome::NoLocalRef => println!("No local external message notes; nothing to push."),
        PushOutcome::Pushed => println!("Pushed external message notes to '{remote}'."),
    }
    Ok(())
}

fn pull(repo: &Repo, configured_remote: &str, arguments: &ArgMatches) -> Result<(), FlowError> {
    let remote = resolve_remote(repo, configured_remote, arguments, "pull messages")?;
    print_pull(messages::fetch_external(repo, &remote).map_err(FlowError::External)?, &remote);
    Ok(())
}

fn sync(repo: &Repo, configured_remote: &str, arguments: &ArgMatches) -> Result<(), FlowError> {
    let remote = resolve_remote(repo, configured_remote, arguments, "sync messages")?;
    let pulled = messages::fetch_external(repo, &remote).map_err(FlowError::External)?;
    let pushed = messages::push_external(repo, &remote).map_err(FlowError::External)?;
    match (pulled, pushed) {
        (PullOutcome::NoRemoteRef, PushOutcome::NoLocalRef) => {
            println!("No external message notes to sync with '{remote}'.");
        }
        (PullOutcome::NoRemoteRef, PushOutcome::Pushed) => {
            println!("Pushed external message notes to '{remote}'.");
        }
        (PullOutcome::UpToDate, PushOutcome::NoLocalRef) => {
            println!("External message notes are up to date with '{remote}'; no local external notes to push.");
        }
        (PullOutcome::UpToDate, PushOutcome::Pushed) => {
            println!("External message notes are up to date with '{remote}' and local notes were pushed.");
        }
        (PullOutcome::Pulled, PushOutcome::NoLocalRef) => {
            println!("Pulled external message notes from '{remote}'; no local external notes to push.");
        }
        (PullOutcome::Pulled, PushOutcome::Pushed) => {
            println!("Synced external message notes with '{remote}'.");
        }
    }
    Ok(())
}

fn print_pull(outcome: PullOutcome, remote: &str) {
    match outcome {
        PullOutcome::NoRemoteRef => {
            println!("No external message notes on remote '{remote}'; nothing to pull.");
        }
        PullOutcome::UpToDate => {
            println!("External message notes are already up to date with '{remote}'.");
        }
        PullOutcome::Pulled => {
            println!("Pulled external message notes from '{remote}'.");
        }
    }
}

fn resolve_remote(
    repo: &Repo,
    configured_remote: &str,
    arguments: &ArgMatches,
    operation: &str,
) -> Result<String, FlowError> {
    let remote = arguments.get_one::<String>("remote").cloned().unwrap_or_else(|| configured_remote.to_owned());
    if !repo.remote_exists(&remote).map_err(|error| FlowError::git("check configured remote", error))? {
        return Err(FlowError::RemoteNotConfigured { remote, operation: operation.to_owned() });
    }
    Ok(remote)
}

fn message_text(arguments: &ArgMatches) -> Result<String, String> {
    let parts = arguments.get_many::<String>("message").map_or_else(Vec::new, |values| values.cloned().collect());
    if parts.len() == 1 && parts[0] == "-" {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text).map_err(|error| format!("read message from stdin: {error}"))?;
        Ok(text)
    } else {
        Ok(parts.join(" "))
    }
}

fn short_commit(commit: &str) -> &str {
    &commit[..commit.len().min(7)]
}

fn short_message_id(id: &str) -> &str {
    &id[..id.len().min(16)]
}
