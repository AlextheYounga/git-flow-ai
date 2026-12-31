use std::path::{Path, PathBuf};

use clap::ArgMatches;

use crate::{
    config::{Config, parse_bool},
    errors::FlowError,
};

#[derive(Clone, Debug)]
pub(super) struct FinishOptions {
    pub strategy: String,
    pub no_fast_forward: bool,
    pub require_fast_forward: bool,
    pub preserve_merges: bool,
    pub squash_message: String,
    pub merge_message: String,
    pub update_message: String,
    pub should_tag: bool,
    pub tag_name: String,
    pub should_sign: bool,
    pub signing_key: String,
    pub tag_message: String,
    pub message_file: Option<PathBuf>,
    pub keep_local: bool,
    pub keep_remote: bool,
    pub should_fetch: bool,
    pub push_branches: bool,
    pub push_tag: bool,
}

impl FinishOptions {
    pub(super) fn resolve(
        config: &Config,
        branch_type: &str,
        short_name: &str,
        full_name: &str,
        matches: &ArgMatches,
        invocation_directory: &Path,
    ) -> Result<Self, FlowError> {
        let branch = config.branches.get(branch_type).ok_or_else(|| {
            FlowError::InvalidInput(format!("unknown topic type '{branch_type}'"))
        })?;
        let key = |name: &str| format!("gitflow.{branch_type}.finish.{name}");
        let configured = |name: &str| config.command_config.get(&key(name));
        let configured_bool = |name: &str| configured(name).is_some_and(|value| parse_bool(value));
        let configured_string = |name: &str| configured(name).cloned().unwrap_or_default();

        let mut use_rebase = branch.upstream_strategy.eq_ignore_ascii_case("rebase");
        if configured_bool("rebase") {
            use_rebase = true;
        }
        if configured_bool("no-rebase") {
            use_rebase = false;
        }
        if matches.get_flag("no-rebase") {
            use_rebase = false;
        }
        if matches.get_flag("rebase") {
            use_rebase = true;
        }

        let mut use_squash = branch.upstream_strategy.eq_ignore_ascii_case("squash");
        if configured_bool("squash") {
            use_squash = true;
        }
        if configured_bool("no-squash") {
            use_squash = false;
        }
        if matches.get_flag("no-squash") {
            use_squash = false;
        }
        if matches.get_flag("squash") {
            use_squash = true;
        }
        let strategy = if use_squash {
            "squash"
        } else if use_rebase {
            "rebase"
        } else {
            "merge"
        };

        let ff_only = matches.get_flag("ff-only");
        if ff_only && (matches.get_flag("no-ff") || matches.get_flag("ff")) {
            return Err(FlowError::InvalidInput(
                "cannot combine --ff-only with --ff or --no-ff".to_owned(),
            ));
        }
        let mut no_fast_forward = configured_bool("no-ff");
        if configured_bool("ff") {
            no_fast_forward = false;
        }
        let mut require_fast_forward = configured_bool("ff-only");
        if matches.get_flag("ff") && !ff_only {
            no_fast_forward = false;
            require_fast_forward = false;
        }
        if matches.get_flag("no-ff") && !ff_only {
            no_fast_forward = true;
            require_fast_forward = false;
        }
        if ff_only {
            no_fast_forward = false;
            require_fast_forward = true;
        }
        if require_fast_forward && strategy == "squash" {
            return Err(FlowError::InvalidInput(
                "cannot combine --ff-only with the squash strategy".to_owned(),
            ));
        }

        let mut preserve_merges = configured_bool("preserve-merges");
        if configured_bool("no-preserve-merges") {
            preserve_merges = false;
        }
        if matches.get_flag("no-preserve-merges") {
            preserve_merges = false;
        }
        if matches.get_flag("preserve-merges") {
            preserve_merges = true;
        }

        let mut should_tag = branch.tag;
        if configured_bool("notag") {
            should_tag = false;
        }
        if matches.get_flag("tag") {
            should_tag = true;
        } else if matches.get_flag("notag") {
            should_tag = false;
        }
        let tag_name = matches
            .get_one::<String>("tag-name")
            .filter(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("{}{}", branch.tag_prefix, short_name));

        let should_sign = if matches.get_flag("sign") {
            true
        } else if matches.get_flag("no-sign") {
            false
        } else {
            configured_bool("sign")
        };
        let signing_key = matches
            .get_one::<String>("signing-key")
            .filter(|key| !key.is_empty())
            .cloned()
            .unwrap_or_else(|| configured_string("signingkey"));
        let tag_message = matches
            .get_one::<String>("message")
            .filter(|message| !message.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("Tagging version {short_name}"));

        let configured_message_file = configured_string("messagefile");
        let message_file = matches
            .get_one::<String>("message-file")
            .filter(|path| !path.is_empty())
            .cloned()
            .or_else(|| (!configured_message_file.is_empty()).then_some(configured_message_file))
            .map(|path| {
                let path = PathBuf::from(path);
                if path.is_absolute() {
                    path
                } else {
                    invocation_directory.join(path)
                }
            });

        let keep = resolve_choice(matches, "keep", "no-keep", configured_bool("keep"));
        let keep_local = keep
            || resolve_choice(
                matches,
                "keep-local",
                "no-keep-local",
                configured_bool("keeplocal"),
            );
        let keep_remote = keep
            || resolve_choice(
                matches,
                "keep-remote",
                "no-keep-remote",
                configured_bool("keepremote"),
            );
        let should_fetch = resolve_choice(
            matches,
            "fetch",
            "no-fetch",
            configured("fetch").is_none_or(|value| parse_bool(value)),
        );
        let push_branches = resolve_choice(matches, "push", "no-push", configured_bool("push"));
        let push_tag_default =
            configured("pushtag").map_or(push_branches, |value| parse_bool(value));
        let push_tag = resolve_choice(matches, "pushtag", "no-pushtag", push_tag_default);

        Ok(Self {
            strategy: strategy.to_owned(),
            no_fast_forward,
            require_fast_forward,
            preserve_merges,
            squash_message: matches
                .get_one::<String>("squash-message")
                .filter(|message| !message.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("Squashed commit of branch '{full_name}'")),
            merge_message: matches
                .get_one::<String>("merge-message")
                .filter(|message| !message.is_empty())
                .cloned()
                .unwrap_or_else(|| configured_string("mergemessage")),
            update_message: matches
                .get_one::<String>("update-message")
                .filter(|message| !message.is_empty())
                .cloned()
                .unwrap_or_else(|| configured_string("updatemessage")),
            should_tag,
            tag_name,
            should_sign,
            signing_key,
            tag_message,
            message_file,
            keep_local,
            keep_remote,
            should_fetch,
            push_branches,
            push_tag,
        })
    }
}

fn resolve_choice(matches: &ArgMatches, positive: &str, negative: &str, configured: bool) -> bool {
    if matches.get_flag(positive) {
        true
    } else if matches.get_flag(negative) {
        false
    } else {
        configured
    }
}
