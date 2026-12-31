use std::io::Write;

use clap::{Arg, ArgMatches, Command};
use clap_complete::aot::{Bash, Fish, PowerShell, Zsh, generate};

use crate::errors::FlowError;

const BASH_BRIDGE: &str = r#"
# Bridge for "git flow" subcommand completion.
_git_flow()
{
    COMP_LINE="${COMP_LINE/git flow/git-flow}"
    COMP_WORDS=("git-flow" "${COMP_WORDS[@]:2}")
    ((COMP_CWORD--))

    if [[ $(type -t compopt) = "builtin" ]]; then
        compopt -o default +o nospace
    fi

    _git__flow git-flow
}
"#;

const ZSH_BRIDGE: &str = r#"_git-flow()
{
    if [[ ${words[1]} == flow ]]; then
        words[1]=git-flow
    fi

"#;

pub fn command() -> Command {
    Command::new("completion")
        .about("Generate shell completion scripts")
        .long_about(
            "Generate shell completion scripts for git-flow.\n\n\
             Bash, Zsh, and Fish support both direct `git-flow` and `git flow` invocation. \
             PowerShell supports direct `git-flow` invocation.",
        )
        .arg(
            Arg::new("shell")
                .index(1)
                .required(true)
                .value_name("SHELL")
                .value_parser(["bash", "zsh", "fish", "powershell"])
                .help("Shell to generate completions for"),
        )
}

pub fn run(matches: &ArgMatches, root: &mut Command) -> Result<(), FlowError> {
    let shell = matches
        .get_one::<String>("shell")
        .expect("required by the command");
    let mut output = Vec::new();

    match shell.as_str() {
        "bash" => {
            generate(Bash, root, "git-flow", &mut output);
            output.extend_from_slice(BASH_BRIDGE.as_bytes());
        }
        "zsh" => {
            generate(Zsh, root, "git-flow", &mut output);
            let script = String::from_utf8(output)
                .map_err(|error| FlowError::External(error.to_string()))?;
            let script = script.replacen("_git-flow() {\n", ZSH_BRIDGE, 1);
            if !script.contains("words[1]=git-flow") {
                return Err(FlowError::External(
                    "zsh completion: failed to inject the git-subcommand bridge".to_owned(),
                ));
            }
            output = script.into_bytes();
        }
        "fish" => {
            generate(Fish, root, "git-flow", &mut output);
            let mut flow = Command::new("flow").disable_help_flag(true);
            for argument in root.get_arguments() {
                flow = flow.arg(argument.clone());
            }
            for subcommand in root.get_subcommands() {
                if subcommand.get_name() != "help" {
                    flow = flow.subcommand(subcommand.clone());
                }
            }
            let mut git = Command::new("git").subcommand(flow);
            let mut git_output = Vec::new();
            generate(Fish, &mut git, "git", &mut git_output);
            let git_script = String::from_utf8(git_output)
                .map_err(|error| FlowError::External(error.to_string()))?;
            // Fish already defines generic __fish_git_* helpers. Keep this
            // generated bridge in its own namespace instead of replacing them.
            let git_script = git_script
                .replace(
                    "__fish_git_global_optspecs",
                    "__fish_git_flow_subcommand_global_optspecs",
                )
                .replace(
                    "__fish_git_needs_command",
                    "__fish_git_flow_subcommand_needs_command",
                )
                .replace(
                    "__fish_git_using_subcommand",
                    "__fish_git_flow_subcommand_using_subcommand",
                );
            output.extend_from_slice(git_script.as_bytes());
        }
        "powershell" => generate(PowerShell, root, "git-flow", &mut output),
        _ => {
            return Err(FlowError::InvalidInput(format!(
                "unsupported shell '{shell}'"
            )));
        }
    }

    std::io::stdout()
        .lock()
        .write_all(&output)
        .map_err(|error| FlowError::External(error.to_string()))
}
