use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{config::Config, config::parse_bool};

#[derive(Clone, Debug, Default)]
pub(super) struct IntegrateOptions {
    pub strategy: String,
    pub no_fast_forward: bool,
    pub preserve_merges: bool,
    pub squash_message: String,
    pub should_tag: bool,
    pub tag_name: String,
    pub should_sign: bool,
    pub signing_key: String,
    pub tag_message: String,
    pub message_file: Option<PathBuf>,
    pub should_fetch: bool,
    pub merge_message: String,
    pub update_message: String,
}

pub(super) fn command() -> Command {
    Command::new("integrate")
        .about("Integrate a base branch into its configured parent")
        .arg(
            Arg::new("branch")
                .index(1)
                .value_name("BRANCH")
                .help("Configured base branch (defaults to the current branch)"),
        )
        .arg(
            Arg::new("continue")
                .short('c')
                .long("continue")
                .action(ArgAction::SetTrue)
                .help("Continue after resolving integration conflicts"),
        )
        .arg(
            Arg::new("abort")
                .short('a')
                .long("abort")
                .action(ArgAction::SetTrue)
                .help("Abort the in-progress integration"),
        )
        .arg(
            Arg::new("tag")
                .long("tag")
                .value_name("VERSION")
                .help("Create an annotated tag with this name on the parent branch"),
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
                .help("Sign the annotated tag"),
        )
        .arg(
            Arg::new("no-sign")
                .long("no-sign")
                .action(ArgAction::SetTrue)
                .help("Do not sign the annotated tag"),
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
            Arg::new("rebase")
                .short('r')
                .long("rebase")
                .action(ArgAction::SetTrue)
                .help("Rebase the source branch onto its parent before integrating"),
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
                .help("Allow a fast-forward when possible"),
        )
        .arg(
            Arg::new("squash")
                .short('S')
                .long("squash")
                .action(ArgAction::SetTrue)
                .help("Squash all source commits into one commit"),
        )
        .arg(
            Arg::new("no-squash")
                .long("no-squash")
                .action(ArgAction::SetTrue)
                .help("Keep the source commits separate"),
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
                .help("Fetch the source and parent branches before integrating"),
        )
        .arg(
            Arg::new("no-fetch")
                .long("no-fetch")
                .action(ArgAction::SetTrue)
                .help("Do not fetch before integrating"),
        )
}

impl IntegrateOptions {
    pub(super) fn resolve(
        config: &Config,
        branch: &str,
        matches: &ArgMatches,
        invocation_directory: &Path,
    ) -> Self {
        let key = |name: &str| format!("gitflow.{branch}.integrate.{name}");
        let has_config = |name: &str| config.command_config.get(&key(name));
        let config_bool = |name: &str| has_config(name).is_some_and(|value| parse_bool(value));
        let config_string = |name: &str| has_config(name).cloned().unwrap_or_default();

        let base_strategy = config
            .branches
            .get(branch)
            .map(|branch| branch.upstream_strategy.to_ascii_lowercase())
            .filter(|strategy| !strategy.is_empty())
            .unwrap_or_else(|| "merge".to_owned());

        let mut use_rebase = base_strategy == "rebase";
        if config_bool("rebase") {
            use_rebase = true;
        }
        if config_bool("no-rebase") {
            use_rebase = false;
        }
        if matches.get_flag("rebase") {
            use_rebase = true;
        }
        if matches.get_flag("no-rebase") {
            use_rebase = false;
        }

        let mut use_squash = base_strategy == "squash";
        if config_bool("squash") {
            use_squash = true;
        }
        if config_bool("no-squash") {
            use_squash = false;
        }
        if matches.get_flag("squash") {
            use_squash = true;
        }
        if matches.get_flag("no-squash") {
            use_squash = false;
        }

        let strategy = if use_squash {
            "squash"
        } else if use_rebase {
            "rebase"
        } else {
            "merge"
        };

        let mut no_fast_forward = config_bool("no-ff");
        if config_bool("ff") {
            no_fast_forward = false;
        }
        if matches.get_flag("no-ff") {
            no_fast_forward = true;
        }
        if matches.get_flag("ff") {
            no_fast_forward = false;
        }

        let mut preserve_merges = config_bool("preserve-merges");
        if config_bool("no-preserve-merges") {
            preserve_merges = false;
        }
        if matches.get_flag("preserve-merges") {
            preserve_merges = true;
        }
        if matches.get_flag("no-preserve-merges") {
            preserve_merges = false;
        }

        let tag_argument = matches.get_one::<String>("tag");
        let mut should_tag = config_bool("tag");
        if tag_argument.is_some() {
            should_tag = true;
        }
        if matches.get_flag("notag") {
            should_tag = false;
        }
        let tag_name = match tag_argument {
            Some(name) => name.clone(),
            None => config_string("tagname"),
        };

        let mut should_sign = config_bool("sign");
        if matches.get_flag("sign") {
            should_sign = true;
        }
        if matches.get_flag("no-sign") {
            should_sign = false;
        }
        let signing_key = matches
            .get_one::<String>("signing-key")
            .cloned()
            .unwrap_or_else(|| config_string("signingkey"));

        let tag_message = matches
            .get_one::<String>("message")
            .cloned()
            .filter(|message| !message.is_empty())
            .unwrap_or_else(|| format!("Integrate {tag_name}"));
        let message_file = matches
            .get_one::<String>("message-file")
            .cloned()
            .filter(|path| !path.is_empty())
            .or_else(|| {
                let configured = config_string("messagefile");
                (!configured.is_empty()).then_some(configured)
            })
            .map(|path| {
                let path = PathBuf::from(path);
                if path.is_absolute() {
                    path
                } else {
                    invocation_directory.join(path)
                }
            });

        let mut should_fetch = has_config("fetch").is_some_and(|value| parse_bool(value));
        if matches.get_flag("fetch") {
            should_fetch = true;
        }
        if matches.get_flag("no-fetch") {
            should_fetch = false;
        }

        Self {
            strategy: strategy.to_owned(),
            no_fast_forward,
            preserve_merges,
            squash_message: matches
                .get_one::<String>("squash-message")
                .filter(|message| !message.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("Squashed commit of branch '{branch}'")),
            should_tag,
            tag_name,
            should_sign,
            signing_key,
            tag_message,
            message_file,
            should_fetch,
            merge_message: matches
                .get_one::<String>("merge-message")
                .filter(|message| !message.is_empty())
                .cloned()
                .unwrap_or_else(|| config_string("mergemessage")),
            update_message: matches
                .get_one::<String>("update-message")
                .filter(|message| !message.is_empty())
                .cloned()
                .unwrap_or_else(|| config_string("updatemessage")),
        }
    }
}
