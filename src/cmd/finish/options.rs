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

#[derive(Clone, Debug, Default)]
struct FinishSelection {
    rebase: Option<bool>,
    squash: Option<bool>,
    ff: bool,
    no_ff: bool,
    ff_only: bool,
    preserve_merges: Option<bool>,
    tag: Option<bool>,
    tag_name: Option<String>,
    sign: Option<bool>,
    signing_key: Option<String>,
    tag_message: Option<String>,
    message_file: Option<String>,
    keep: Option<bool>,
    keep_local: Option<bool>,
    keep_remote: Option<bool>,
    fetch: Option<bool>,
    push_branches: Option<bool>,
    push_tag: Option<bool>,
    squash_message: Option<String>,
    merge_message: Option<String>,
    update_message: Option<String>,
}

impl FinishSelection {
    fn from_matches(matches: &ArgMatches) -> Self {
        let nonempty = |name: &str| {
            matches
                .get_one::<String>(name)
                .filter(|value| !value.is_empty())
                .cloned()
        };
        Self {
            rebase: if matches.get_flag("rebase") {
                Some(true)
            } else if matches.get_flag("no-rebase") {
                Some(false)
            } else {
                None
            },
            squash: if matches.get_flag("squash") {
                Some(true)
            } else if matches.get_flag("no-squash") {
                Some(false)
            } else {
                None
            },
            ff: matches.get_flag("ff"),
            no_ff: matches.get_flag("no-ff"),
            ff_only: matches.get_flag("ff-only"),
            preserve_merges: if matches.get_flag("preserve-merges") {
                Some(true)
            } else if matches.get_flag("no-preserve-merges") {
                Some(false)
            } else {
                None
            },
            tag: if matches.get_flag("tag") {
                Some(true)
            } else if matches.get_flag("notag") {
                Some(false)
            } else {
                None
            },
            tag_name: nonempty("tag-name"),
            sign: if matches.get_flag("sign") {
                Some(true)
            } else if matches.get_flag("no-sign") {
                Some(false)
            } else {
                None
            },
            signing_key: nonempty("signing-key"),
            tag_message: nonempty("message"),
            message_file: nonempty("message-file"),
            keep: if matches.get_flag("keep") {
                Some(true)
            } else if matches.get_flag("no-keep") {
                Some(false)
            } else {
                None
            },
            keep_local: if matches.get_flag("keep-local") {
                Some(true)
            } else if matches.get_flag("no-keep-local") {
                Some(false)
            } else {
                None
            },
            keep_remote: if matches.get_flag("keep-remote") {
                Some(true)
            } else if matches.get_flag("no-keep-remote") {
                Some(false)
            } else {
                None
            },
            fetch: if matches.get_flag("fetch") {
                Some(true)
            } else if matches.get_flag("no-fetch") {
                Some(false)
            } else {
                None
            },
            push_branches: if matches.get_flag("push") {
                Some(true)
            } else if matches.get_flag("no-push") {
                Some(false)
            } else {
                None
            },
            push_tag: if matches.get_flag("pushtag") {
                Some(true)
            } else if matches.get_flag("no-pushtag") {
                Some(false)
            } else {
                None
            },
            squash_message: nonempty("squash-message"),
            merge_message: nonempty("merge-message"),
            update_message: nonempty("update-message"),
        }
    }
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
        let selection = FinishSelection::from_matches(matches);
        Self::resolve_with_selection(
            config,
            branch_type,
            short_name,
            full_name,
            &selection,
            invocation_directory,
        )
    }

    pub(super) fn for_ship(
        config: &Config,
        branch_type: &str,
        short_name: &str,
        full_name: &str,
        invocation_directory: &Path,
        fetch: bool,
        push: bool,
    ) -> Result<Self, FlowError> {
        let selection = FinishSelection {
            keep: Some(false),
            keep_local: Some(false),
            keep_remote: Some(true),
            fetch: Some(fetch),
            push_branches: Some(push),
            push_tag: Some(push),
            tag_message: Some(format!("Release {short_name}")),
            ..FinishSelection::default()
        };
        Self::resolve_with_selection(
            config,
            branch_type,
            short_name,
            full_name,
            &selection,
            invocation_directory,
        )
    }

    fn resolve_with_selection(
        config: &Config,
        branch_type: &str,
        short_name: &str,
        full_name: &str,
        selection: &FinishSelection,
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
        if let Some(rebase) = selection.rebase {
            use_rebase = rebase;
        }

        let mut use_squash = branch.upstream_strategy.eq_ignore_ascii_case("squash");
        if configured_bool("squash") {
            use_squash = true;
        }
        if configured_bool("no-squash") {
            use_squash = false;
        }
        if let Some(squash) = selection.squash {
            use_squash = squash;
        }
        let strategy = if use_squash {
            "squash"
        } else if use_rebase {
            "rebase"
        } else {
            "merge"
        };

        let ff_only = selection.ff_only;
        if ff_only && (selection.no_ff || selection.ff) {
            return Err(FlowError::InvalidInput(
                "cannot combine --ff-only with --ff or --no-ff".to_owned(),
            ));
        }
        let mut no_fast_forward = configured_bool("no-ff");
        if configured_bool("ff") {
            no_fast_forward = false;
        }
        let mut require_fast_forward = configured_bool("ff-only");
        if selection.ff && !ff_only {
            no_fast_forward = false;
            require_fast_forward = false;
        }
        if selection.no_ff && !ff_only {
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
        if let Some(selected) = selection.preserve_merges {
            preserve_merges = selected;
        }

        let mut should_tag = branch.tag;
        if configured_bool("notag") {
            should_tag = false;
        }
        if let Some(tag) = selection.tag {
            should_tag = tag;
        }
        let tag_name = selection
            .tag_name
            .clone()
            .unwrap_or_else(|| format!("{}{}", branch.tag_prefix, short_name));

        let should_sign = selection.sign.unwrap_or_else(|| configured_bool("sign"));
        let signing_key = selection
            .signing_key
            .clone()
            .unwrap_or_else(|| configured_string("signingkey"));
        let tag_message = selection
            .tag_message
            .clone()
            .unwrap_or_else(|| format!("Tagging version {short_name}"));

        let configured_message_file = configured_string("messagefile");
        let message_file = selection
            .message_file
            .clone()
            .or_else(|| (!configured_message_file.is_empty()).then_some(configured_message_file))
            .map(|path| {
                let path = PathBuf::from(path);
                if path.is_absolute() {
                    path
                } else {
                    invocation_directory.join(path)
                }
            });

        let keep = selection.keep.unwrap_or_else(|| configured_bool("keep"));
        let keep_local = keep
            || selection
                .keep_local
                .unwrap_or_else(|| configured_bool("keeplocal"));
        let keep_remote = keep
            || selection
                .keep_remote
                .unwrap_or_else(|| configured_bool("keepremote"));
        let should_fetch = selection
            .fetch
            .unwrap_or_else(|| configured("fetch").is_none_or(|value| parse_bool(value)));
        let push_branches = selection
            .push_branches
            .unwrap_or_else(|| configured_bool("push"));
        let push_tag_default =
            configured("pushtag").map_or(push_branches, |value| parse_bool(value));
        let push_tag = selection.push_tag.unwrap_or(push_tag_default);

        Ok(Self {
            strategy: strategy.to_owned(),
            no_fast_forward,
            require_fast_forward,
            preserve_merges,
            squash_message: selection
                .squash_message
                .clone()
                .unwrap_or_else(|| format!("Squashed commit of branch '{full_name}'")),
            merge_message: selection
                .merge_message
                .clone()
                .unwrap_or_else(|| configured_string("mergemessage")),
            update_message: selection
                .update_message
                .clone()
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
