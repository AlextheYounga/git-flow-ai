use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};

use crate::{config::ConfigOverrides, errors::FlowError, git::ConfigScope};

#[derive(Debug)]
pub(super) struct InitOptions {
    pub(super) defaults: bool,
    pub(super) create_branches: bool,
    pub(super) force: bool,
    pub(super) preset: String,
    pub(super) custom: bool,
    main_branch: String,
    develop_branch: String,
    feature_prefix: String,
    fix_prefix: String,
    refactor_prefix: String,
    release_prefix: String,
    hotfix_prefix: String,
    support_prefix: String,
    tag_prefix: String,
    pub(super) local: bool,
    global: bool,
    system: bool,
    file: String,
    pub(super) shared: bool,
    pub(super) create_repository: bool,
    pub(super) no_skills: bool,
}

impl InitOptions {
    pub(super) fn from_matches(matches: &ArgMatches) -> Self {
        let text = |name| matches.get_one::<String>(name).cloned().unwrap_or_default();
        let flag = |name| matches.get_flag(name);

        Self {
            defaults: flag("defaults"),
            create_branches: !flag("no-create-branches"),
            force: flag("force"),
            preset: text("preset"),
            custom: flag("custom"),
            main_branch: text("main"),
            develop_branch: text("develop"),
            feature_prefix: text("feature"),
            fix_prefix: text("fix"),
            refactor_prefix: text("refactor"),
            release_prefix: text("release"),
            hotfix_prefix: text("hotfix"),
            support_prefix: text("support"),
            tag_prefix: text("tag"),
            local: flag("local"),
            global: flag("global"),
            system: flag("system"),
            file: text("file"),
            shared: flag("shared"),
            create_repository: flag("init"),
            no_skills: flag("no-skills"),
        }
    }

    pub(super) fn has_config_overrides(&self) -> bool {
        [
            &self.main_branch,
            &self.develop_branch,
            &self.feature_prefix,
            &self.fix_prefix,
            &self.refactor_prefix,
            &self.release_prefix,
            &self.hotfix_prefix,
            &self.support_prefix,
            &self.tag_prefix,
        ]
        .iter()
        .any(|value| !value.is_empty())
    }

    pub(super) fn is_non_interactive(&self) -> bool {
        self.defaults || !self.preset.is_empty() || self.custom || self.has_config_overrides()
    }

    pub(super) fn overrides(&self) -> ConfigOverrides {
        ConfigOverrides {
            main_branch: self.main_branch.clone(),
            develop_branch: self.develop_branch.clone(),
            feature_prefix: self.feature_prefix.clone(),
            fix_prefix: self.fix_prefix.clone(),
            refactor_prefix: self.refactor_prefix.clone(),
            release_prefix: self.release_prefix.clone(),
            hotfix_prefix: self.hotfix_prefix.clone(),
            support_prefix: self.support_prefix.clone(),
            tag_prefix: self.tag_prefix.clone(),
            ..ConfigOverrides::default()
        }
    }

    pub(super) fn selected_scope(&self, directory: &Path) -> Result<ConfigScope, FlowError> {
        let selected = [self.local, self.global, self.system, !self.file.is_empty(), self.shared]
            .into_iter()
            .filter(|value| *value)
            .count();
        if selected > 1 {
            return Err(FlowError::InvalidInput(
                "cannot use multiple scope options together; specify only one of --shared, --local, --global, --system, or --file"
                    .to_owned(),
            ));
        }

        if self.global {
            return Ok(ConfigScope::Global);
        }
        if self.system {
            return Ok(ConfigScope::System);
        }
        if self.local {
            return Ok(ConfigScope::Local);
        }
        if self.file.is_empty() {
            return Ok(ConfigScope::Default);
        }

        let path = PathBuf::from(&self.file);
        let path = if path.is_absolute() { path } else { directory.join(path) };
        let parent = path.parent().unwrap_or(directory);
        if !parent.is_dir() {
            return Err(FlowError::External(format!("config file directory does not exist: {}", parent.display())));
        }
        Ok(ConfigScope::File(path))
    }
}

pub(super) fn command() -> Command {
    Command::new("init")
        .about("Initialize git-flow in a repository")
        .long_about(
            "Initialize git-flow in a repository.\n\
             This will set up the necessary configuration for git-flow to work.\n\n\
             You can use presets for common workflows:\n\
               --preset=classic    Traditional GitFlow with main, develop, feature, release, hotfix\n\
               --preset=github     GitHub Flow with main and feature branches\n\
               --preset=gitlab     GitLab Flow with production, staging, main, feature, and hotfix\n\n\
             Configuration scope options control where settings are stored:\n\
               --local             Store in repository's .git/config (default write location)\n\
               --global            Store in user's ~/.gitconfig\n\
               --system            Store in system-wide /etc/gitconfig\n\
               --file=<path>       Store in specified file\n\
               --shared            Write a committable .gitflow file and copy it into local config\n\n\
             Init also installs the bundled agent skills (git-flow with its\n\
               planning and recall references, and contextual-commits) into\n\
               ~/.agents/skills, or into .agents/skills at the repository root when\n\
               --local is given. Existing skill entries are never modified, and\n\
               --no-skills skips the skill installation. Init also installs and\n\
               chains pre-commit, commit-msg, post-commit, and pre-push hooks:\n\
               pre-commit enforces agent session identity for positively identified\n\
               harness callers; commit-msg adds authorship trailers only in coauthor\n\
               mode, prints an agent-only branch note reminder when a planning note\n\
               exists, and prints advisory coordination notices; post-commit captures\n\
               exact session prompts and model authorship; pre-push refuses accidental\n\
               pushes of the local coordination messages notes ref.\n\n\
             Outside a git repository, --init creates one in the current directory and then\n\
             initializes git-flow in it; without --init an interactive run asks first, and a\n\
             non-interactive run fails. The created repository's initial branch is the\n\
             resolved git-flow trunk.\n\n\
             Use --custom for interactive custom configuration.\n\
             Unset branch settings use global git-flow configuration, then built-in defaults.",
        )
        .arg(
            Arg::new("force")
                .long("force")
                .short('f')
                .action(ArgAction::SetTrue)
                .help("Force reconfiguration even if already initialized"),
        )
        .arg(
            Arg::new("defaults")
                .long("defaults")
                .short('d')
                .action(ArgAction::SetTrue)
                .help("Use resolved defaults without prompting"),
        )
        .arg(
            Arg::new("no-create-branches")
                .long("no-create-branches")
                .action(ArgAction::SetTrue)
                .help("Don't create branches even if they don't exist"),
        )
        .arg(
            Arg::new("preset")
                .long("preset")
                .short('p')
                .value_name("PRESET")
                .help("Use preset configuration (classic|github|gitlab)"),
        )
        .arg(
            Arg::new("custom")
                .long("custom")
                .action(ArgAction::SetTrue)
                .help("Use custom configuration with interactive setup"),
        )
        .arg(
            Arg::new("main")
                .long("main")
                .short('m')
                .value_name("BRANCH")
                .help("Main branch name"),
        )
        .arg(
            Arg::new("develop")
                .long("develop")
                .short('e')
                .value_name("BRANCH")
                .help("Develop branch name"),
        )
        .arg(
            Arg::new("feature")
                .long("feature")
                .value_name("PREFIX")
                .help("Feature branch prefix"),
        )
        .arg(
            Arg::new("fix")
                .long("fix")
                .value_name("PREFIX")
                .help("Fix branch prefix"),
        )
        .arg(
            Arg::new("refactor")
                .long("refactor")
                .value_name("PREFIX")
                .help("Refactor branch prefix"),
        )
        .arg(
            Arg::new("release")
                .long("release")
                .short('r')
                .value_name("PREFIX")
                .help("Release branch prefix"),
        )
        .arg(
            Arg::new("hotfix")
                .long("hotfix")
                .short('x')
                .value_name("PREFIX")
                .help("Hotfix branch prefix"),
        )
        .arg(
            Arg::new("support")
                .long("support")
                .short('s')
                .value_name("PREFIX")
                .help("Support branch prefix"),
        )
        .arg(
            Arg::new("tag")
                .long("tag")
                .short('t')
                .value_name("PREFIX")
                .help("Version tag prefix"),
        )
        .arg(
            Arg::new("init")
                .long("init")
                .action(ArgAction::SetTrue)
                .help("Create a git repository in the current directory if there is none"),
        )
        .arg(
            Arg::new("local")
                .long("local")
                .action(ArgAction::SetTrue)
                .help("Store configuration in repository's .git/config"),
        )
        .arg(
            Arg::new("global")
                .long("global")
                .action(ArgAction::SetTrue)
                .help("Store configuration in user's global ~/.gitconfig"),
        )
        .arg(
            Arg::new("system")
                .long("system")
                .action(ArgAction::SetTrue)
                .help("Store configuration in system-wide /etc/gitconfig"),
        )
        .arg(
            Arg::new("file")
                .long("file")
                .value_name("PATH")
                .help("Store configuration in specified file"),
        )
        .arg(
            Arg::new("shared")
                .long("shared")
                .action(ArgAction::SetTrue)
                .help("Write a committable .gitflow file at the repo root and copy it into local config (mutually exclusive with the other scope flags)"),
        )
        .arg(
            Arg::new("no-skills")
                .long("no-skills")
                .action(ArgAction::SetTrue)
                .help("Do not install the bundled agent skills during initialization"),
        )
}
