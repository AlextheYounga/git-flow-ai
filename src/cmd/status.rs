use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{errors::FlowError, status, workspace::Workspace};

pub(super) fn command() -> Command {
    Command::new("status")
        .about("Show a branch, worktree, context, and coordination briefing")
        .arg(Arg::new("branch").value_name("BRANCH").help("Local branch to inspect instead of the current branch"))
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Emit the complete structured status with availability and freshness fields"),
        )
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let Workspace { directory, repo, config } = Workspace::open_initialized()?;
    let requested = matches.get_one::<String>("branch").map(String::as_str);
    let output = status::collect(&directory, &repo, &config, requested)?;
    if matches.get_flag("json") {
        let rendered = status::render_json(&output).map_err(FlowError::External)?;
        print!("{rendered}");
    } else {
        print!("{}", status::render_human(&output));
    }
    Ok(())
}
