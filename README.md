# git-flow-ai

**Your repository was always a memory system. We just stopped writing to it.**

git-flow-ai is Git Flow with a persistent memory for AI coding agents. The
reasons behind your code go into Git as labelled paragraphs in the commit
messages and notes you were writing anyway, and recall finds them again by the
file, directory, or branch you are changing. That matters because, without it, a
fresh agent can read your code but not the reasons behind it: it repeats failed
experiments, mistakes workarounds for conventions, and reopens decisions you
already settled. There is no separate memory server, and nothing extra to keep
in sync.

## What you get

- **Recall** — the decisions, constraints, rejected approaches, and lessons
  behind the code you are changing, found by file, directory, or branch.
- **Handoffs** — `git flow status` briefs a branch and `git flow recall`
  supplies its reasoning, so the next agent picks up where the last one stopped.
- **Coordination** — agents discover each other's active worktrees and exchange
  branch-targeted messages, so overlapping work surfaces while it is still
  cheap to change. Everything is advisory; nothing blocks a Git operation.
- **Git Flow** — the whole branch workflow, reimplemented in Rust: features,
  fixes, releases, hotfixes, linked worktrees, integration, and
  `git flow release ship` for a one-command release.

Recall and notes need no setup and work in any repository; the coordination
features and worktrees build on `git flow init`.

## A decision, recorded and found again

You write the reason once, in the commit that does the work:

```text
feat(auth): store revocable sessions in SQLite

intent: Let an administrator revoke access before the next request.

rejected: Redis would add a service to deploy and monitor. Revisit this if
multiple application hosts need to share sessions.
```

Months later, someone changing `src/auth/session.rs` — human or agent — asks
what was already considered:

```sh
git flow recall --path src/auth/session.rs --kind rejected
```

```text
branch feature/login-flow · HEAD 4a6f1c2 · 1 changed paths · 4 commits
coverage: query mode · 38 candidates · 12 refs searched
path src/auth/session.rs (file, locality exact): file src/auth/session.rs

4a6f1c2 [file:src/auth/session.rs] current_branch 2026-11-04T09:12:40Z feat(auth): store revocable sessions in SQLite
  body/rejected: rejected: Redis would add a service to deploy and monitor. Revisit this if multiple application hosts need to share sessions.
```

Illustrative output, trimmed to the relevant lines. The rejection earns its
keep because it names the condition that would make Redis the right choice
after all.

Commit messages travel with every clone; notes and messages need an explicit
push or pull. And recall only reports what someone wrote down: a file nobody
explained returns nothing.

## Install

```sh
cargo install git-flow-ai
```

Requires Rust 1.85 or newer. The executable is built as `git-flow`, so Git's own
subcommand lookup makes every command available as `git flow ...` in any
repository. See the [reference](docs/reference.md#install) for other options.

`git flow recall` runs in any checkout and leaves your working tree, index, and
commits untouched. It may record local notes about the prompts and models that
produced past commits:

```sh
git flow recall
```

## Start a workflow

```sh
git flow init --defaults
git flow feature start login-flow
git flow notes add --branch --kind intent --message "Add passkey sign-in"
```

`init` also installs two bundled agent skills, `git-flow` and
`contextual-commits`, that teach coding agents to record intent, decisions,
constraints, rejected approaches, and discoveries in the commits and notes they
write anyway. The skills teach the habit; the reasons still have to be written
down.

A branch's planning note says what the branch is trying to accomplish. Status
points the next reader at that note and at any messages waiting for the branch;
recall returns the note and the branch's recent reasoning:

```sh
git flow status
git flow recall
```

When the work verifies, finish it:

```sh
git flow feature finish login-flow
```

## Work in parallel

Agents on different branches can see each other's work and trade messages, with
no server to run:

```sh
# Another agent, elsewhere in the repo, sees who is working and sends a heads-up.
git flow agents list
git flow messages send --branch feature/login-flow "I'm changing the session API."

# On feature/login-flow, the next agent sees the message in its briefing and replies.
git flow status
git flow messages reply <message-id> "Thanks, I'll adapt the login flow."
```

Coordination is advisory: overlap warnings and messages never block a Git
operation, and messages stay in this clone until you publish them deliberately.

This has run for real. In a local trial, two agents took the two halves of a
discount feature with briefs that never mentioned Git Flow or each other. They
found the bundled skill on their own, negotiated a shared discount contract over
branch messages in under a minute, and split ownership of the shared docs. Their
branches merged cleanly and the combined test suite passed. [Read the full
account →](docs/why.md#two-agents-one-contract)

## Documentation

- [Why git-flow-ai?](docs/why.md) — the case for storing reasoning in Git
- [Full command reference](docs/reference.md)
- [Agent skills](docs/reference.md#agent-skills)

Built in Rust as a reimplementation of
[git-flow-next](https://github.com/gittower/git-flow-next). BSD 2-Clause — see
[LICENSE](LICENSE).
