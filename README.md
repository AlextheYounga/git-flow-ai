# git-flow-ai

**Your repository was always a memory system. We just stopped writing to it.**

git-flow-ai is Git Flow with persistent engineering memory for coding agents,
built in Rust. A fresh agent can read your code, but not the reasons behind it:
it repeats failed experiments, mistakes workarounds for conventions, and
re-litigates decisions you already made. git-flow-ai keeps that knowledge in Git
as labelled paragraphs in the commit bodies and notes you were writing anyway,
and retrieves it by file, directory, or branch. No separate memory server.

## See it in action

Starting a topic branch used to hang on some Linux desktops. The culprit was the
clipboard helper: a background process kept the error stream open, so waiting
for all the output meant waiting for it to let go of the clipboard. The tempting
fix, discarding stderr, would have ended the hang and hidden the tool's useful
error messages. The rejected tradeoff is recorded on the commit that fixed it:

```sh
git flow recall --path src/cmd/topic/start/starter.rs --kind rejected
```

> rejected: Using Stdio::null() for stderr everywhere, because clipboard
> failures would lose the tool's diagnostic message.

[From the commit that fixed the hang.](https://github.com/AlextheYounga/git-flow-ai/commit/f0e48572206af367cba7eb0850b5ed1fad753b2a)
The next agent that reaches for the tempting fix finds this first. [The full
story is in this repository's own history.](docs/why.md)

## What you get

- **Recall** — decisions, constraints, rejected approaches, and lessons, found
  by the file, directory, or branch you're changing, drawn from commit messages
  and Git notes.
- **Handoffs** — `git flow status` briefs a branch: its planning note, recent
  work, and pending messages, so the next agent resumes without archaeology.
- **Coordination** — agents discover each other's active worktrees from
  detected worktree activity and local session evidence, and exchange
  branch-targeted messages; you get warnings about overlapping work.
  Everything is advisory; nothing blocks a Git operation.
- **Git Flow** — the full branch workflow: features, fixes, releases, hotfixes,
  linked worktrees, integration, and `git flow release ship` for a one-command
  release.

## Install

```sh
cargo install git-flow-ai
```

Requires Rust 1.85 or newer. The executable is built as `git-flow`, so Git's
subcommand lookup makes every command available as `git flow ...` in any
repository. More options in the [reference](docs/reference.md#install).

Try `recall` right now in any checkout. It leaves your working tree, index, and
branch history unchanged, but may update local prompt and authorship notes under
the default configuration:

```sh
git flow recall
```

## Start a workflow

```sh
git flow init --defaults
git flow feature start login-flow
git flow notes add --branch --kind intent --message "Add passkey sign-in"
```

`init` installs two bundled agent skills, `git-flow` and `contextual-commits`,
that teach coding agents to record intent, decisions, constraints, rejected
approaches, and discoveries in the commits and notes they write anyway. The
skills install with init; the reasons still have to be written down.

Hand the branch to another agent: it catches up with `git flow status` and
`git flow recall`, then continues the same workflow. When the work verifies:

```sh
git flow feature finish login-flow
```

## Work in parallel

Agents on different branches can see each other's work and trade messages,
with no server to run:

```sh
# Another agent, elsewhere in the repo, sees who is working and sends a heads-up.
git flow agents list
git flow messages send --branch feature/login-flow "I'm changing the session API."

# On feature/login-flow, the next agent sees the message in its briefing and replies.
git flow status
git flow messages reply <message-id> "Thanks, I'll adapt the login flow."
```

Coordination is advisory: overlap warnings and messages never block a Git
operation, and messages stay in this clone unless you publish them
deliberately.

And it has already run for real. In a local trial, two agents took the two
halves of a discount feature with briefs that never mentioned Git Flow or
each other. They found the bundled skill on their own, negotiated a shared
discount contract over branch messages in under a minute, and split
ownership of the shared docs. Their branches merged cleanly and the combined
test suite passed. [Read the full account
→](docs/why.md#two-agents-one-contract)

## Documentation

- [Why git-flow-ai?](docs/why.md)
- [Full command reference](docs/reference.md)
- [Agent skills](docs/reference.md#agent-skills)

Built in Rust as a reimplementation of
[git-flow-next](https://github.com/gittower/git-flow-next). BSD 2-Clause — see
[LICENSE](LICENSE).
