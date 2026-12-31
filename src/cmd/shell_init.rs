use std::io::Write;

use clap::{Arg, ArgMatches, Command};

use crate::errors::FlowError;

pub(super) fn command() -> Command {
    Command::new("shell-init")
        .about("Print a shell integration script")
        .long_about(
            "Print a shell script that makes git-flow change your shell's directory.\n\n\
             Source the output from your shell startup file to let git-flow commands \
             change directories through GIT_FLOW_CD_FILE.",
        )
        .arg(
            Arg::new("shell")
                .value_name("SHELL")
                .num_args(0..=1)
                .help("Shell to initialize: bash, zsh, or fish"),
        )
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let Some(shell) = matches.get_one::<String>("shell") else {
        return Err(FlowError::InvalidCommandArgument(
            "accepts 1 arg(s), received 0\nUsage:\n  git-flow shell-init <shell>".to_owned(),
        ));
    };
    let script = match shell.as_str() {
        "bash" => format!("{POSIX_NAV_CORE}{BASH_TAIL}"),
        "zsh" => format!("{POSIX_NAV_CORE}{ZSH_TAIL}"),
        "fish" => FISH_INIT.to_owned(),
        _ => {
            return Err(FlowError::InvalidCommandArgument(format!(
                "invalid argument \"{shell}\" for \"git-flow shell-init\""
            )));
        }
    };
    std::io::stdout()
        .write_all(script.as_bytes())
        .map_err(|error| FlowError::git("write shell initialization script", error.to_string()))
}

const POSIX_NAV_CORE: &str = r#"__git_flow_nav() {
    local __gf_file=""
    __gf_file=$(mktemp "${TMPDIR:-/tmp}/git-flow-cd.XXXXXX") || {
        command git-flow "$@"
        return $?
    }

    local __gf_status=0
    GIT_FLOW_CD_FILE="$__gf_file" command git-flow "$@" || __gf_status=$?

    if [ -s "$__gf_file" ]; then
        local __gf_dest=""
        IFS= read -r __gf_dest < "$__gf_file" || :
        if [ -n "$__gf_dest" ]; then
            cd -- "$__gf_dest" || printf 'git-flow: cannot enter %s\n' "$__gf_dest" >&2
        fi
    fi

    rm -f "$__gf_file"
    return $__gf_status
}

git() {
    if [ "${1:-}" = "flow" ]; then
        shift
        __git_flow_nav "$@"
        return $?
    fi
    command git "$@"
}
"#;

const BASH_TAIL: &str = r#"
case ":$SHELLOPTS:" in
    *:posix:*) : ;;
    *) eval '
git-flow() {
    __git_flow_nav "$@"
}
' ;;
esac
"#;

const ZSH_TAIL: &str = r#"
git-flow() {
    __git_flow_nav "$@"
}
"#;

const FISH_INIT: &str = r#"function __git_flow_nav --description 'Run git-flow and act on its navigation channel'
    set -l gf_dir /tmp
    if test -n "$TMPDIR"
        set gf_dir $TMPDIR
    end
    set -l gf_file (mktemp "$gf_dir/git-flow-cd.XXXXXX")
    if test -z "$gf_file"
        command git-flow $argv
        return $status
    end

    env GIT_FLOW_CD_FILE="$gf_file" git-flow $argv
    set -l gf_status $status

    if test -s "$gf_file"
        read -l gf_dest <"$gf_file"
        if test -n "$gf_dest"
            if not cd "$gf_dest"
                echo "git-flow: cannot enter $gf_dest" >&2
            end
        end
    end

    rm -f "$gf_file"
    return $gf_status
end

function git-flow --description 'git-flow with automatic directory switching'
    __git_flow_nav $argv
end

function git --description 'git with git-flow directory switching'
    if test (count $argv) -gt 0; and test "$argv[1]" = flow
        set -e argv[1]
        __git_flow_nav $argv
        return $status
    end
    command git $argv
end
"#;
