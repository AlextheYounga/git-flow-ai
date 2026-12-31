# git-flow-ai

`git-flow-ai` is a Rust reimplementation of [git-flow-next](https://github.com/gittower/git-flow-next).
It ports the Go implementation command for command, aiming for behavioral parity,
and installs as `git-flow`, so it drops into Git's subcommand lookup and works as
`git flow` in any repository.

Configuration is compatible out of the box: it reads the same Git config keys and
committable `.gitflow` file, and it imports existing git-flow-avh configuration on
`init`. An AI-first orientation shows up in the workflow surface: every topic
lifecycle command runs pre and post hooks a repository can attach policy to, and
branch note anchors survive publish, track, rename, update, and finish.

## Install

Requires Rust 1.85 or newer (edition 2024).

```sh
cargo install git-flow-ai
```

Or from a source checkout:

```sh
git clone https://github.com/AlextheYounga/git-flow-ai
cd git-flow-ai
cargo install --locked
```

The package is named `git-flow-ai` on crates.io, but the executable is built as
`git-flow`. Git resolves `git flow ...` to any `PATH` executable named
`git-flow`, so no alias is needed. `compile.sh` is an alternative that builds a
release binary into `./bin/`.

## Quick start

```sh
git flow init --defaults     # classic layout: main, develop, feature, release, hotfix
git flow feature start login-flow
git flow feature finish login-flow
```

`init` also offers the `classic`, `github`, and `gitlab` presets, interactive
`--custom` setup, per-scope config targets (`--local`, `--global`, `--system`,
`--file=<path>`), and `--shared`, which writes a committable `.gitflow` file and
mirrors it into local Git config. Every clone can verify its copy with
`git flow config status` and re-apply it with `git flow config sync`.

## Commands

Topic types (`feature`, `bugfix`, `release`, `hotfix`, `support`) share one
lifecycle: `start`, `publish`, `track`, `checkout`, `list`, `rename`, `delete`,
`finish`, and `update`. Top-level `finish`, `delete`, `publish`, `rename`, and
`rebase` act on the currently checked-out topic without repeating its type.

| Command | Purpose |
| --- | --- |
| `git flow init` | Initialize a repository, with presets or custom configuration |
| `git flow config add/delete/edit/rename/list/status/sync` | Manage base branches and topic types, including shared `.gitflow` |
| `git flow <type> ...` | Full topic lifecycle for each branch type |
| `git flow worktree add/remove/list/prune/path` | Linked worktrees for any branch |
| `git flow update`, `git flow integrate` | Sync a branch from its parent; integrate a base branch upward |
| `git flow overview` | Show workflow configuration and active topics |
| `git flow recall` | Find relevant project reasoning in commit messages and Git notes |
| `git flow shell-init` | Print a shell script that lets commands change your directory |
| `git flow completion` | Emit completions for bash, zsh, fish, and PowerShell |

Run `git flow <command> --help` for the full option set of any command.

## Recall

`git flow recall` collects relevant commit messages and `refs/notes/commits` context in one command. Without `--prompts` it is read-only: it does not change refs, notes, the index, or the working tree.

`--prompts` also reports the user prompts that led to each commit. Prompt provenance lives in the local-only `refs/notes/prompts` ref, which `git-flow` never pushes or fetches automatically. With `--prompts`, `recall` lazily records missing prompt provenance for the reported commits from OpenCode's local SQLite database (and so may write to `refs/notes/prompts`; it still never changes `refs/notes/commits`, the index, or the working tree). Commits with no recorded prompts omit prompt output entirely. `publish` and `finish` also record prompt notes locally, and `finish` and `update --rebase`/`rebase` carry them across rewritten commits. Set `gitflow.prompts.enabled=false` to disable prompt recording; already-stored local prompt notes remain readable with `recall --prompts`.

Stored prompt text is complete (secrets matching a small fixed set of patterns are masked with `[redacted]` before storage). `recall --prompts` displays at most 4 KiB per prompt; read the full note with `git notes --ref=prompts show <commit>`, or add `--full` to a `--commit` query to lift the per-prompt display cap. In v1, prompt lookup understands OpenCode sessions only; commits made through other tools simply have no prompt records. Manual rebases or amends outside `git flow` are matched on the next recall/publish on a best-effort basis.

With no selectors or filters, it reports the current branch's commits after its branch-note anchor, including the anchor's note. Without an anchor it searches up to the latest 20 first-parent commits and says so.

```sh
git flow recall
git flow recall --path src/auth/session.rs --locality nearest --kind rejected
git flow recall --scope auth --kind constraint
git flow recall --changed
git flow recall --search "refresh token" --format json
git flow recall --commit 084f5fe --full
git flow recall --prompts
git flow recall --commit 084f5fe --prompts --full
```

Paths are resolved relative to the caller and searched as repository-relative paths. File paths follow renames, including deleted files; directory paths search recursively but do not follow directory renames. `--locality` selects `exact` (default), `nearest`, or `directory`, and never adds the repository root as an implicit level.

Selectors (`--path`, `--scope`, `--changed`) form a union; `--kind`, `--search`, and `--limit` narrow the result. Scope matching checks conventional-commit scopes, legacy scoped context labels, and paths containing the scope term. Each commit reports how it matched and its reachability (`current_branch`, `other_refs`, `both`, or `unreferenced`). Evidence is labelled `commit/context`, `body/<kind>`, `note/<kind>`, or `note/context`.

The default output budget is 12,000 bytes. `--max-bytes 0` disables it. When output is truncated, the footer or JSON coverage reports omitted record and evidence counts; `--format json` also reports the branch window, searched paths, locality levels, and refs searched.

## Shell integration

git-flow commands that switch branches or worktrees can move your shell with them.
Source the generated wrapper in your startup file:

```sh
eval "$(git flow shell-init bash)"   # also: zsh, fish
```

The wrapper runs `git-flow` with a navigation channel (`GIT_FLOW_CD_FILE`) and
enters the destination the command reports, covering `start --worktree`,
`checkout`, `finish`, `delete`, and `worktree add/remove`.

## Development

```sh
cargo test          # CLI scenarios run the real binary against isolated Git repositories
./compile.sh        # release build into ./bin/
```

The test suite translates scenarios from the upstream Go implementation and
executes them through the real `git-flow` binary in temporary repositories,
including local bare remotes, hooks, and GPG signing where the scenario calls for
them. `docs/references/git-flow-next` may point at a local checkout of the
upstream source for comparison while porting.

## License

BSD 2-Clause. See [LICENSE](LICENSE) for the full text and attribution to
git-flow-next, git-flow (AVH Edition), and the original git-flow.
