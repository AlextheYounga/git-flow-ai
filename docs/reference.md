# git-flow-ai reference manual

The complete operational documentation for git-flow-ai: installation details,
every command, and the behaviors that matter in daily use. For the project
overview, see the [README](../README.md); for the reasoning behind storing
engineering knowledge in Git, see [Why git-flow-ai?](why.md).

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
git flow init --defaults     # main, develop, feature, fix, refactor, release, hotfix, support
git flow feature start login-flow
git flow feature finish login-flow
```

`init` resolves settings with precedence: explicit flags, then global git-flow
configuration, then built-in defaults. New topic branches create empty
note-anchor commits by default; `fix` and `release` are exempt by default, and
`--note` explicitly adds one. `gitflow.notes.enabled=false` or `--no-note`
disables notes when needed. Linked
worktrees default to `.worktrees/<branch>` under the repository root, and `init`
adds `/.worktrees/` to `.git/info/exclude`. `init` also installs and chains
local commit hooks. The `pre-commit` hook blocks a commit by default only when
the caller is a positively identified agent harness without an identifiable
session; the error prints a registration and retry path. Humans, CI, unknown
callers, and generic inherited markers are never blocked, and the absence of a
prompt or model alone never blocks. Set `gitflow.agents.enforcement=warn` to
allow the same commit with a warning. The `commit-msg` hook adds authorship
trailers only when the repository selects `coauthor` mode, prints a branch-note
reminder when a known agent harness is detected on a branch with a planning
note, and prints advisory coordination notices with pending message bodies and
overlapping active topic branches. The `post-commit` hook resolves the exact
OpenCode, Pi, Claude Code, or Codex session's prompts and model live for the
successfully created commit and records model authorship in the default `notes`
mode; `--no-verify` bypasses pre-commit enforcement but still runs post-commit
capture for the current exact session. `gitflow.prompts.enabled=false`
disables prompt capture and plain recall's prompt display; authorship mode
`none` disables attribution, and `GITFLOW_AUTHORSHIP_SKIP` skips attribution
without disabling prompt capture or identity enforcement. Prompt and authorship
notes stay local and are never pushed or fetched by hooks, and captured prompt
text is redacted before storage.
A `pre-push` guard refuses accidental pushes of the local coordination messages
ref (including mirror pushes). Like any local hook, identity enforcement and
the guard can be bypassed with `--no-verify`.

Starting a topic branch prints a one-line starter prompt on its own line in the
form `Branch: <branch>`, extended with ` · Worktree: <absolute path>` when a
worktree was created. Interactive human terminals copy that line to the
clipboard using `wl-copy`, `xclip`, `pbcopy`, or `clip` on Windows;
`--clipboard` forces the copy, `--no-clipboard` skips it, and a failed copy
only warns. Piped and agent-harness runs never touch the clipboard.

Finishing, integrating, and updating check for merge conflicts before changing
the worktree. A conflicting operation is refused and leaves the branches and
worktree untouched; set `gitflow.merge.allowUnsafe=true` (for example,
`git config --global gitflow.merge.allowUnsafe true`) to allow the merge and
resolve conflicts with `--continue` or `--abort`.

`init` also offers the `classic`, `github`, and `gitlab` presets, interactive
`--custom` setup, per-scope config targets (`--local`, `--global`, `--system`,
`--file=<path>`), and `--shared`, which writes a committable `.gitflow` file and
mirrors it into local Git config. Every clone can verify its copy with
`git flow config status` and re-apply it with `git flow config sync`. Init also
installs the bundled agent skills (see [Agent skills](#agent-skills)) unless
`--no-skills` is given.

## Commands

Topic types (`feature`, `fix`, `refactor`, `release`, `hotfix`, `support`) share one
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
| `git flow status` | Brief a branch, checkout, base and upstream, context, coordination, worktrees, and skills |
| `git flow notes` | List, view, push, pull, and sync Git notes |
| `git flow agents` | Inspect detected worktree activity and agent evidence, registration history, and install the opt-in notice hook |
| `git flow messages` | Send, list, reply, delete, and explicitly publish coordination messages |
| `git flow release ship` | Start, version-bump, commit, and finish a complete release |
| `git flow recall` | Find relevant project reasoning in commit messages and Git notes |
| `git flow skills add/list` | Install the bundled agent skills globally or per repository |

Every topic lifecycle command runs pre and post hooks
(`pre-flow-<type>-<action>`, `post-flow-<type>-<action>`) that a repository can
attach policy to; a failing pre-hook stops the operation.

`git flow worktree remove <branch>` removes a branch's linked checkout while
keeping the branch; add `--all` to delete the branch too.

Inspection commands follow a shared chronology rule: time-bearing results are ordered from the most recent meaningful change to the past, with explicit timestamps, and bounded views keep the newest entries. Topic branch lists, `overview` active topics, and linked worktree listings order branches and checkouts by latest commit activity and show the timestamp.

Run `git flow <command> --help` for the full option set of any command.

## Status

`git flow status [BRANCH] [--json]` prints a briefing for the current branch or another local branch. It does not alter the worktree, index, refs, or harness stores; it may update a short-lived local activity cache under `.git/gitflow`. Human output mirrors `git status` in shape but only reports what git cannot: it deliberately does not restate working-tree changes, upstream relations, or history, which remain available from `git status` and `git log`. It shows:

- a header naming the branch and its configured parent;
- warnings first: attention exceptions, any paused flow-managed update, integrate, or finish operation with its continue/abort commands, and the configured-parent relationship only when `git status` would not already convey it — behind or diverged from the parent (with a `git flow update` hint), a missing or unavailable parent, or an ahead/up-to-date relation when no upstream is configured;
- where the branch is checked out when that is not the current worktree, or that it is not checked out anywhere;
- the planning note anchor hash with its last update time — the note body and post-anchor history are not restated in human output (use `--json`, `git flow notes view <hash>`, or `git flow recall`);
- pending branch messages from local notes and any fetched external notes, newest-first with send times and a reply command hint; bounded lists keep the newest messages;
- one repo-wide worktree view: branch-led entries with the inspected checkout marked `●` and other worktrees marked `○`, a diff summary versus HEAD (`⇣<files> +<adds> -<dels>`, with `?` when untracked files exist, or `clean`), the latest commit for other worktrees, and detected recent activity and agent evidence nested underneath. Activity is recent worktree evidence within 15 seconds; agent evidence comes from processes and local harness session stores, not registrations;
- only the affected installed skills when something is wrong (unavailable inspection, differing content, or a partially installed scope), omitting healthy scopes and current skills; and
- facts that are merely empty — no planning note or no pending messages — collapsed into one closing line instead of separate sections.

Human output wraps to the detected terminal width (terminal size for a terminal stdout, otherwise a valid `COLUMNS` for piped output) using hanging indents that preserve each line's indentation, so narrow terminals and tabs stay readable; with no known width, lines are unwrapped. `--json` output is never wrapped.

Status never fetches, publishes, synchronizes messages or notes, installs skills, or modifies the index, worktree, refs, or registrations. It may refresh `.git/gitflow/activity.json` under `.git/gitflow/activity.lock`; parallel callers share that cache for five seconds and filter raw observation timestamps against the 15-second activity window. Remote-tracking facts are labeled as last fetched; external message notes appear only as fresh as the last explicit `git flow messages pull` or `sync`. Missing checkouts or failed optional inspections are explicit unavailable states, not clean or empty values.

`--json` returns all sections with `schema_version` 2, `complete`, explicit state/detail fields, bounded collections with totals and truncation flags, and an `attention` list. Worktree entries carry detected `recent_activity_at`, `recent_activity_source`, and `agents` instead of registration-derived participants. Exit status is successful whenever the requested status is reportable, including dirty, diverged, conflicted, or message-bearing branches; invalid usage or a missing requested branch is an error.

## Ship a release

`git flow release ship` runs a complete release for the configured `release` topic from its
configured start point (normally `develop`):

```sh
git flow release ship --patch          # or --minor, --major, or an explicit VERSION
git flow release ship 1.2.0 --exclude crates/internal-tool/Cargo.toml
git flow release ship --minor --push   # also push updated branches and the release tag
```

It requires a completely clean working tree (including untracked files) and must be run from the
configured release start point branch. It starts the release branch in the current worktree, updates
tracked `Cargo.toml`, `package.json`, and `pyproject.toml` versions (and lockfiles where applicable),
commits the changes as `build: bump version to VERSION`, and then finishes through the normal release
merge, tag, and auto-update flow. Version bump flags infer the next version from consistent manifests,
or from stable release tags / release commit subjects reachable from `HEAD` when no manifest provides
one. A project-specific updater can be provided with `--update-command PATH`.

The default remote policy is local-only: no fetch, no branch or tag push, and the remote release branch
is kept. Pass `--fetch` to fetch before starting and finishing, and `--push` to push the updated branches
and tag after finishing. If a step fails after the release branch is started, the release and changes are
left in place for inspection; no rollback is attempted.

## Agent coordination

Coordination messages and notices are advisory and use Git and git-flow only. They never block a Git operation and never change a command's exit status; commit-time agent identity enforcement is a separate pre-commit policy described under [Quick start](#quick-start).

- `git flow status` and `git flow agents list` use one shared detector for recent worktree activity and agent evidence. It combines staged worktree evidence — the worktree `HEAD` reflog, top-level timestamps, a changed Git snapshot, then a recursive filesystem scan only when earlier checks find nothing — with process evidence and local harness session-store evidence (OpenCode SQLite and Claude Code, Codex, and Pi JSONL) associated with an observed worktree. Registration reports, branch reflogs, and shared message identities are not used to decide who is working. Results are cached in the clone's common Git metadata for five seconds under a file lock, and callers filter raw timestamps to the 15-second activity window. `git flow agents list [--json]` shows detected activity on each observed worktree and then registration history separately.
- Registration remains available for commit authorship, not routine status discovery. `git flow agents register --name "..." --task "..." --model "..."` records a persistent local participant report used only as a session-matched authorship fallback; the installed Git hooks may prompt for it when a commit needs that fallback. Reports live in the clone's shared Git metadata, are visible across linked worktrees and the main checkout, allow several participants per checkout and several reported locations per participant, and are never synchronized between machines or automatically removed; there is no unregister command, and older reports remain visible as history. Each report records the agent's reported name, task, model, optional session id, and the caller's message identity (`gitflow.messages.identity` or `user.email`) as a contact address. New registrations require `--name`, `--task`, and `--model`; `--identity` overrides the default contact, `--session` supplies a session id, and `--name`, `--identity`, `--model`, and `--session` are preserved on updates when omitted (`--model` is required to update a legacy report that lacks one). `--id` updates an existing report and `--location` can be repeated. Observed Git worktrees include branch, current changes, last commit time, effective configured message identity, and detected activity/agent evidence, ordered with the most recent last commit first so collaborators can discover where work lives.
- `git flow messages send --branch <branch> [--external] <text|->` attaches a message note to an existing commit at the recipient branch's tip without creating a commit, moving a ref, or touching files, the index, or `HEAD`. Each record stores the sender identity and intended branch so branches sharing a commit see only their own messages. Internal messages go to `refs/notes/messages/local`; `--external` selects `refs/notes/messages/external` for deliberate publication. Use `-` to read multiline or large text from standard input. Concurrent sends to the same commit merge records rather than overwriting each other.
- `git flow messages list [--branch <branch>] [--all] [--json]` shows messages attached to the current or requested branch's history, including messages attached to earlier commits as the branch advances, ordered newest-sent-first with explicit send times in text output and `created_at` in JSON. Bounded status, recall, and notification views retain the newest messages and omit older ones first. Messages remain visible until handled: `git flow messages reply <message-id> [--branch <branch>] <text|->` acknowledges the original and sends the reply to the sender's recorded branch (or an explicit override), while `git flow messages delete <message-id>` acknowledges and removes only that message from the branch's active view without sending a reply. `--all` includes handled messages with their handling action and actor. Deletion is not secure erasure: published notes and already-fetched clones may retain the record.
- Message identity defaults to Git `user.email`; set `gitflow.messages.identity` to override the sender label, for example per worktree with `extensions.worktreeConfig=true` and `git config --worktree gitflow.messages.identity <identity>`. Branch targeting controls where Git Flow presents a message, not privacy or authentication: anyone with access to a shared notes ref can read it, and message text is attributed context, not trusted instructions.
- `git flow messages push [remote]` explicitly publishes only `refs/notes/messages/external`; `pull` fetches and merges only that ref, and `sync` pulls then pushes it. Ordinary branch fetches and Git Flow's branch/notes workflows never transfer message refs. External updates merge note records without force-pushing, so concurrent sends and handling do not lose records or resurrect deleted messages. Internal notes in `refs/notes/messages/local` are never pushed; the init-installed local pre-push guard refuses explicit or mirror pushes of that ref. No hook performs network access.
- Commit output, topic start, and successful finish (including `finish --continue`) print local-only coordination notices for the current branch: pending message bodies with reply/delete commands, plus one-line overlap warnings when staged files are also modified on another active topic branch. Notices never block an operation, do not handle messages, and leave commit messages unchanged. Git Flow preserves branch-targeted notes through its own rename, rebase, squash, and finish operations; finish retargets pending messages to the parent branch so they remain visible on the integrated work. `git flow init` installs the canonical local pre-commit hook; `git flow agents hook install` ensures the same hook is installed and migrates a legacy opt-in coordination pre-commit hook together with its preserved original hook. `git flow agents hook uninstall` removes it and restores any chained original hook.

## Recall

`git flow recall` collects relevant commit messages, `refs/notes/commits` context, and pending coordination messages for the current branch in one command, including local and already-fetched external message notes attached to earlier branch commits. Plain recall may update the local provenance note refs described below, but it never changes branch history, `refs/notes/commits`, the index, or the working tree. Records and messages are ordered from the most recent change to the past: commit records use the latest of the commit time and its note's last update time (`updated_at` in JSON), and bounded output retains the newest records, messages, and prompts while reporting older omissions. The text briefing includes timestamps and a `messages` section with reply/delete commands, and JSON output includes a `messages` array and `coverage.omitted_messages` when the output budget omits entries.

`--prompts` explicitly reports the user prompts that led to each commit. Prompt provenance lives in `refs/notes/prompts`. When `gitflow.prompts.enabled=true` (the default), the installed commit hooks capture and attach prompts for exact OpenCode, Pi, Claude Code, and Codex sessions at commit time, plain recall includes prompts automatically, and plain recall and `recall --prompts` lazily record missing prompt provenance for the reported commits from OpenCode's local SQLite database, so either form may write to that ref. With `gitflow.prompts.enabled=false`, commit hooks do not capture prompts, plain recall omits prompts, and explicit `recall --prompts` still reads already-stored notes without deriving or recording new ones. Git Flow never fetches or pushes this ref automatically; ordinary Git can publish or retrieve it explicitly. Commits with no recorded prompts omit prompt output entirely. `publish` and `finish` also record prompt notes locally, and `finish` and `update --rebase`/`rebase` carry them across rewritten commits.

`--authorship` explicitly reports which models made each commit and displays one `model:` line per distinct model. Plain recall includes authorship automatically when `gitflow.authorship.mode=notes` (the default) or `coauthor`:

- `notes`: model records live as JSONL in `refs/notes/authorship`. In this mode, plain recall and `recall --authorship` lazily record missing ones from OpenCode's local SQLite database. The installed hooks capture an exact OpenCode, Pi, Claude Code, or Codex session's model at commit time when possible; otherwise they use the participant report whose session id matches the caller's session environment (`GIT_FLOW_SESSION_ID`, `OPENCODE_SESSION_ID`, `CLAUDE_CODE_SESSION_ID`, `PI_SESSION_ID`, or `CODEX_THREAD_ID`), then `gitflow.authorship.model`. Matching by worktree, message identity, or elapsed time alone is never used because checkouts and identities can be reused by later callers. Other tools without a supported local session store rely on that session-matched registration fallback for attribution. `publish` and `finish` capture missing records, and `finish` and `update --rebase`/`rebase` carry them across rewritten commits. Git Flow never fetches or pushes this ref automatically; ordinary Git can publish or retrieve it explicitly.
- `coauthor` (public): plain recall and `recall --authorship` report `Co-authored-by: provider/model <provider.model@models.invalid>` trailers. `git flow init` installs and chains a `commit-msg` hook that adds those trailers to ordinary agent commits, using the same captured or session-matched registered model and configured fallback, and git-flow adds the union of topic models to squash and merge integration commits. This mode never writes authorship notes, avoiding duplicate attribution.
- `none`: plain recall omits model authorship, and no attribution is recorded or derived. Explicit `recall --authorship` still reads existing notes or trailers without deriving or writing new records.

Model attribution is skipped for mechanical release version-bump commits (`build: bump version to ...`) and is unavailable for commits when neither an exact supported harness session, a session-matched participant registration, nor `gitflow.authorship.model` provides a model.

Stored prompt text is complete (secrets matching a small fixed set of patterns are masked with `[redacted]` before storage). Recall displays at most 4 KiB per prompt; read the full note with `git notes --ref=prompts show <commit>`, or add `--full` to a `--commit` query to lift the per-prompt display cap. Lazy recall derivation understands OpenCode sessions only, while commit-time prompt and model capture also reads exact Pi, Claude Code, and Codex sessions; commits from other tools need a session-matched reported model in their participant registration or `gitflow.authorship.model` to be attributed. Manual rebases or amends outside `git flow` are matched on the next recall/publish on a best-effort basis.

With no selectors or filters, it reports the current branch's commits after its branch-note anchor, including the anchor's note. Without an anchor it searches up to the latest 20 first-parent commits and says so.

```sh
git flow recall
git flow recall --path src/auth/session.rs --locality nearest --kind rejected
git flow recall --scope auth --kind constraint
git flow recall --changed
git flow recall --search "refresh token" --format json
git flow recall --commit 084f5fe --full
git flow recall --prompts
git flow recall --authorship
git flow recall --commit 084f5fe --prompts --authorship --full
```

Paths are resolved relative to the caller and searched as repository-relative paths. File paths follow renames, including deleted files; directory paths search recursively but do not follow directory renames. `--locality` selects `exact` (default), `nearest`, or `directory`, and never adds the repository root as an implicit level.

Selectors (`--path`, `--scope`, `--changed`) form a union; `--kind`, `--search`, and `--limit` narrow the result. Scope matching checks conventional-commit scopes, legacy scoped context labels, and paths containing the scope term. Each commit reports how it matched and its reachability (`current_branch`, `other_refs`, `both`, or `unreferenced`). Evidence is labelled `commit/context`, `body/<kind>`, `note/<kind>`, `note/context`, or `review/context`. Review records stay separate from planning evidence so their findings are not interpreted as labelled decisions or intent; `--search` still matches their text.

The default output budget is 12,000 bytes. `--max-bytes 0` disables it. When output is truncated, the footer or JSON coverage reports omitted record and evidence counts; `--format json` also reports the branch window, searched paths, locality levels, and refs searched.

## Notes

Agents looking for project reasoning should run `git flow recall` first. Use `git flow notes add` to record structured reasoning or arbitrary Markdown and `git flow notes review` for dated review records; the rest of `notes` browses and transfers note text directly.

Starting a topic that creates a note anchor prints a brief reminder to record its intent and material decisions in the planning note. Finishing a topic whose anchor has no note or only whitespace reminds the caller to update that note before integration; finishing with a populated note stays quiet. Both reminders appear for humans and agents and never block the operation. If checking the note fails during finish, it warns without blocking. An ordinary `git commit` also prints a reminder when a known agent harness is detected (`OPENCODE`, `OPENCODE_SESSION_ID`, or `CLAUDE_CODE_SESSION_ID` is non-empty) and the branch already has a planning note; it is best-effort, never blocks the commit, and does not modify the commit or note. Human commits and unrecognized agents stay quiet.

```sh
git flow notes add --branch --kind decision --message "..."
git flow notes add --commit <REV> --kind learned --message "..."
git flow notes add --branch <<'EOF'
# Planning note

## Open questions

What should happen when…?
EOF
git flow notes review --branch --reviewed <REV> <<'EOF'
## Findings

- Preview can leave stale values.

## Scope

Reviewed the preview workflow and its functional tests.
EOF
git flow notes list
git flow notes list --ref review --plain
git flow notes view HEAD --ref review
git flow notes push
git flow notes pull --remote upstream
git flow notes sync
```

- `git flow notes add (--branch | --commit <REV>)` writes to `refs/notes/commits` on the current branch's note anchor or an explicit commit. With `--kind <KIND> --message <TEXT>`, it adds a labelled reasoning paragraph using `intent`, `decision`, `rejected`, `constraint`, or `learned` so `git flow recall` reports the kind. Without those options, it reads arbitrary Markdown from stdin without adding a heading or label. The note is created when absent; existing content is preserved and separated from the new entry by a blank line. Missing anchors, unknown commits, empty content, and conflicting inputs fail without changing notes. The command never pushes or synchronizes notes.
- `git flow notes review (--branch | --commit <REV>) [--reviewed <REV>]` writes a separate dated review record to `refs/notes/commits` on the selected target, reading Markdown from stdin. The reviewed commit defaults to `HEAD` and is recorded by full hash; it can differ from the attachment target, which is usually an older branch anchor. Each record includes its UTC recording time, and multiple reviews append without rewriting existing notes or earlier reviews. Missing anchors, unknown commits, empty content, marker injection, and conflicting inputs fail without changing notes. Recall reports review records as `review/context` instead of parsing their content as planning kinds. The command never pushes or synchronizes notes.
- `git flow notes list [--ref <REF>] [--plain]` opens an interactive selector and renders the chosen note as Markdown in a human terminal. Notes are ordered by when the note itself was last updated (newest first), not by the annotated commit's date, so a recent update to an old branch anchor still appears first. When piped, with `--plain`, or without an interactive terminal it prints one `<short-hash>  <UTC timestamp or unknown>  <title>` line per note. An empty or absent ref prints `No notes found.`. If an agent harness is detected on a terminal (a non-empty `OPENCODE`, `OPENCODE_SESSION_ID`, or `CLAUDE_CODE_SESSION_ID` environment variable), it exits with an error that points to `git flow recall` and `--plain` instead of hanging on a prompt.
- `git flow notes view [OBJECT] [--ref <REF>] [--raw]` shows the note for `OBJECT` (default `HEAD`). It renders Markdown in a human terminal and writes the exact note text when piped, with `--raw`, or when an agent harness is detected.
- `--ref` accepts either a short name such as `review` or a full path such as `refs/notes/review`, defaults to `commits`, and is validated with `git check-ref-format`.
- `git flow notes push`, `pull`, and `sync` transfer only `refs/notes/commits` and accept `--remote <REMOTE>`. The remote defaults to `--remote`, then git-flow's configured remote (`gitflow.origin`), then `origin`. `push` is non-force; `pull` fetches and merges with `git notes merge -s manual` and never pushes; `sync` pulls and then pushes, stopping before pushing when a merge conflict occurs and reporting the native `git notes --ref=refs/notes/commits merge --commit` / `--abort` recovery commands.

`list` and `view` are read-only; `add` and `review` write only `refs/notes/commits`. They do not require `git flow init` and work in linked worktrees. Branch workflow commands (`publish`, `track`, `finish`) continue to synchronize notes tied to topic branch anchors in `refs/notes/commits`; renamed or rewritten branch anchor mappings are kept in the clone-local git-flow state directory rather than a notes ref. `notes push`, `pull`, and `sync` never transfer `refs/notes/prompts`, `refs/notes/authorship`, or either `refs/notes/messages/*` ref.

## Agent skills

`git flow init` installs the bundled agent skills for AI agent harnesses
automatically. By default they go to `~/.agents/skills`, a location OpenCode
and other harnesses scan globally; pass `--local` to init to install them into
`.agents/skills` at the repository root instead (committable with the project),
or `--no-skills` to skip installation. Init never modifies an existing skill
entry, and an installation failure is a warning rather than an init failure.

Two skills are bundled:

- `git-flow` — the workflow in this manual for agents: branch selection, topic
  lifecycle, worktrees, hooks, publish/finish, planning notes, and recall. Its
  `SKILL.md` is the entry document; `references/planning.md` and
  `references/recall.md` are read on demand from the skill's base directory.
- `contextual-commits` — commit message and Git note conventions.

Manage them directly with:

```sh
git flow skills add                   # install all skills globally
git flow skills add git-flow          # install selected skills
git flow skills add --local           # install into <repo>/.agents/skills
git flow skills add --force           # replace existing entries
git flow skills list                  # bundled skills and install status
```

`skills add` leaves an existing entry untouched unless `--force` is given;
`--force` replaces the whole entry (including symlinks, without following
them). Entries whose content already matches the bundle are reported as up to
date. `skills list` reports each skill as `missing`, `up to date`, or `differs`
when any file in its directory differs from the bundle.

## Development

```sh
cargo test          # CLI scenarios run the real binary against isolated Git repositories
./compile.sh        # release build into ./bin/
```

The test suite executes scenarios through the real `git-flow` binary in
temporary repositories,
including local bare remotes, hooks, and GPG signing where the scenario calls for
them. `docs/references/git-flow-next` may point at a local checkout of the
upstream source for comparison while porting.
