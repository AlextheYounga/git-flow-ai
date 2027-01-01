use std::env;
use std::path::Path;

use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{
    chronology::format_timestamp,
    coordination::{
        agents::{self, AgentList, RegisterRequest},
        hook,
    },
    errors::FlowError,
    git::Repo,
    workspace::Workspace,
};

pub(super) fn command() -> Command {
    Command::new("agents")
        .about("Inspect detected agent activity in observed worktrees and registration history")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("list")
                .about("Show detected worktree activity and agent evidence, observed Git worktrees, and registration history")
                .arg(Arg::new("json").long("json").action(ArgAction::SetTrue).help("Emit JSON")),
        )
        .subcommand(
            Command::new("register")
                .about("Record this participant locally; reports persist for the clone")
                .arg(Arg::new("task").long("task").value_name("TASK").required(true).help("Reported task summary"))
                .arg(Arg::new("id").long("id").value_name("ID").help("Update an existing participant id"))
                .arg(
                    Arg::new("name").long("name").value_name("NAME").help(
                        "Agent name recorded for session-matched authorship; required for new registrations and preserved on updates",
                    ),
                )
                .arg(
                    Arg::new("location")
                        .long("location")
                        .value_name("PATH")
                        .action(ArgAction::Append)
                        .help(
                            "Recorded worktree path for authorship history; not used for activity detection; repeat as needed",
                        ),
                )
                .arg(Arg::new("identity").long("identity").value_name("IDENTITY").help(
                    "Message identity others can send to; shared by anyone using it; defaults to \
                         gitflow.messages.identity or user.email",
                ))
                .arg(Arg::new("model").long("model").value_name("MODEL").help(
                    "Model name reported by this participant; required unless updating a report that already has one",
                ))
                .arg(Arg::new("session").long("session").value_name("SESSION").help("Optional session id")),
        )
        .subcommand(
            Command::new("hook")
                .about("Install or remove the local git-flow pre-commit hook")
                .subcommand_required(true)
                .arg_required_else_help(true)
                .subcommand(Command::new("install").about("Install the chained local pre-commit hook"))
                .subcommand(
                    Command::new("uninstall").about("Remove the git-flow pre-commit hook and restore any chained hook"),
                ),
        )
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let directory =
        env::current_dir().map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    let Workspace { repo, .. } = Workspace::open_initialized()?;
    match matches.subcommand() {
        Some(("list", arguments)) => list(&repo, arguments),
        Some(("register", arguments)) => register(&repo, &directory, arguments),
        Some(("hook", arguments)) => manage_hook(&repo, arguments),
        None => Ok(()),
        Some((name, _)) => Err(FlowError::InvalidInput(format!("unregistered agents command: {name}"))),
    }
}

fn list(repo: &Repo, arguments: &ArgMatches) -> Result<(), FlowError> {
    let listed = agents::list(repo).map_err(FlowError::External)?;
    if arguments.get_flag("json") {
        let json = serde_json::to_string_pretty(&listed)
            .map_err(|error| FlowError::External(format!("serialize agent list: {error}")))?;
        println!("{json}");
        return Ok(());
    }
    print_agent_list(&listed);
    Ok(())
}

fn print_agent_list(listed: &AgentList) {
    println!("Observed worktrees (Git facts and detected activity)");
    if listed.worktrees.is_empty() {
        println!("  No worktrees observed.");
    }
    for worktree in &listed.worktrees {
        let branch = worktree.branch.as_deref().unwrap_or("(detached)");
        let main = if worktree.main { " (main)" } else { "" };
        println!("  {} [{branch}]{main}", worktree.path);
        let changes = worktree.changed_files.map_or_else(
            || "changes unknown".to_owned(),
            |count| {
                if count == 0 { "clean".to_owned() } else { format!("{count} changed") }
            },
        );
        match (worktree.last_commit_at, worktree.last_commit.as_deref()) {
            (Some(at), Some(subject)) => {
                println!("    {changes}; last commit at {}: {subject}", format_timestamp(at));
            }
            _ => println!("    {changes}; last commit: no commits"),
        }
        if let Some(recent_at) = worktree.recent_activity_at {
            match worktree.recent_activity_source.as_deref() {
                Some(source) => {
                    println!("    recent activity: {source} at {}", format_timestamp(recent_at));
                }
                None => println!("    recent activity at {}", format_timestamp(recent_at)),
            }
        }
        for agent in &worktree.agents {
            let mut parts = vec![format!("agent: {}", agent.harness)];
            if let Some(model) = agent.model.as_deref() {
                parts.push(format!("model: {model}"));
            }
            if let Some(last_active_at) = agent.last_activity_at {
                parts.push(format!("last active {}", format_timestamp(last_active_at)));
            }
            if let Some(session_id) = agent.session_id.as_deref() {
                parts.push(format!("session: {session_id}"));
            }
            if let Some(parent_session_id) = agent.parent_session_id.as_deref() {
                parts.push(format!("parent session: {parent_session_id}"));
            }
            if let Some(workdir) = agent.workdir.as_deref() {
                parts.push(format!("workdir: {workdir}"));
            }
            if let Some(pid) = agent.pid {
                parts.push(format!("pid: {pid}"));
            }
            parts.push(format!("evidence: {}", agent.evidence));
            println!("    {}", parts.join(" · "));
        }
        if let Some(identity) = worktree.message_identity.as_deref() {
            println!("    message identity: {identity}");
        }
    }
    println!();
    if listed.reports.is_empty() {
        println!("No local participants registered.");
        return;
    }
    println!("Registered reports (history; not used for activity detection)");
    for participant in &listed.reports {
        if let Some(name) = participant.name.as_deref() {
            println!("  {name}");
            println!("    Participant: {}", participant.id);
        } else {
            println!("  {}", participant.id);
        }
        println!("    Task: {}", participant.task);
        if let Some(identity) = participant.identity.as_deref() {
            println!("    Contact: {identity}");
        }
        match participant.model.as_deref() {
            Some(model) => println!("    Model: {model}"),
            None => println!("    Model: not reported"),
        }
        if let Some(session) = participant.session_id.as_deref() {
            println!("    Session: {session}");
        }
        if !participant.locations.is_empty() {
            let locations = participant
                .locations
                .iter()
                .map(|location| {
                    location
                        .branch
                        .as_deref()
                        .map_or_else(|| location.path.clone(), |branch| format!("{} [{branch}]", location.path))
                })
                .collect::<Vec<_>>()
                .join(", ");
            println!("    Reported locations: {locations}");
        }
        println!("    Registered: {}", format_timestamp(participant.registered_at));
        println!("    Updated: {}", format_timestamp(participant.updated_at));
    }
}

fn register(repo: &Repo, directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let task = arguments.get_one::<String>("task").map_or("", String::as_str);
    let id = arguments.get_one::<String>("id").map(String::as_str);
    let locations = arguments.get_many::<String>("location").map_or_else(Vec::new, |values| values.cloned().collect());
    let name = arguments.get_one::<String>("name").map(String::as_str);
    let session = arguments.get_one::<String>("session").map(String::as_str);
    let identity = arguments.get_one::<String>("identity").map(String::as_str);
    let model = arguments.get_one::<String>("model").map(String::as_str);
    let record = agents::register(
        repo,
        directory,
        RegisterRequest { task, id, name, locations: &locations, session, identity, model },
    )
    .map_err(FlowError::External)?;
    println!("Registered participant '{}'.", record.id);
    if let Some(name) = record.name.as_deref() {
        println!("Name: {name}");
    }
    println!("Task: {}", record.task);
    if let Some(identity) = record.identity.as_deref() {
        println!("Contact: {identity}");
    }
    if let Some(model) = record.model.as_deref() {
        println!("Model: {model}");
    }
    if let Some(session) = record.session_id.as_deref() {
        println!("Session: {session}");
    }
    Ok(())
}

fn manage_hook(repo: &Repo, arguments: &ArgMatches) -> Result<(), FlowError> {
    match arguments.subcommand() {
        Some(("install", _)) => {
            hook::install(repo).map_err(FlowError::External)?;
            println!("Installed local git-flow pre-commit hook.");
            Ok(())
        }
        Some(("uninstall", _)) => {
            hook::uninstall(repo).map_err(FlowError::External)?;
            println!("Removed git-flow pre-commit hook.");
            Ok(())
        }
        None => Ok(()),
        Some((name, _)) => Err(FlowError::InvalidInput(format!("unregistered agents hook command: {name}"))),
    }
}
