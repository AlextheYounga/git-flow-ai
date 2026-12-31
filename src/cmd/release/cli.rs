use clap::{Arg, ArgAction, Command};

pub(super) fn command() -> Command {
    Command::new("ship")
        .about("Start, version-bump, and finish a release branch")
        .long_about(
            "Start a release branch from its configured start point, update project version \
             manifests and lockfiles, commit the version bump, and finish the release through \
             the normal merge, tag, and child-branch update workflow.",
        )
        .arg(
            Arg::new("version")
                .index(1)
                .value_name("VERSION")
                .required_unless_present_any(["patch", "minor", "major"])
                .conflicts_with_all(["patch", "minor", "major"])
                .help("Explicit release version (unless --patch, --minor, or --major is given)"),
        )
        .arg(
            Arg::new("patch")
                .long("patch")
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["minor", "major"])
                .help("Increment the patch version"),
        )
        .arg(
            Arg::new("minor")
                .long("minor")
                .action(ArgAction::SetTrue)
                .conflicts_with("major")
                .help("Increment the minor version and reset the patch version"),
        )
        .arg(
            Arg::new("major")
                .long("major")
                .action(ArgAction::SetTrue)
                .help("Increment the major version and reset the minor and patch versions"),
        )
        .arg(
            Arg::new("exclude")
                .long("exclude")
                .action(ArgAction::Append)
                .value_name("PATH")
                .help("Repository-relative manifest path to leave unchanged (repeatable)"),
        )
        .arg(
            Arg::new("update-command")
                .long("update-command")
                .value_name("PATH")
                .help(
                    "Run an additional project-specific updater with the version as its argument",
                ),
        )
        .arg(
            Arg::new("fetch")
                .long("fetch")
                .action(ArgAction::SetTrue)
                .help("Fetch from the configured remote before starting and finishing"),
        )
        .arg(
            Arg::new("push")
                .long("push")
                .action(ArgAction::SetTrue)
                .help("Push updated branches and the release tag after finishing"),
        )
}
