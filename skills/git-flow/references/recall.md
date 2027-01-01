# Context Recall

Run `git flow recall` and synthesize what it reports. Plain recall follows the
configured provenance defaults and may update local prompt and authorship note
refs; it never changes branch history, `refs/notes/commits`, the index, or the
working tree. Git Flow does not automatically fetch or push those provenance
refs, but ordinary Git can publish or retrieve them explicitly. If the command
is not installed or the repository has no history, say so when relevant and
continue from available project context.

## Invocation Mapping

Check how `recall` was invoked and run the matching command:

| Invocation | Command |
| --- | --- |
| No arguments (branch briefing) | `git flow recall` |
| Path (`recall src/auth/session.ts`) | `git flow recall --path <path>` |
| Bare word (`recall auth`) | `git flow recall --scope <scope>` |
| `word(word)` (`recall rejected(auth)`) | `git flow recall --scope <scope> --kind <word>` |

Refine any query with:

- `--changed` — include commits touching staged, unstaged, and untracked
  paths.
- `--search "text"` — keep evidence containing this case-insensitive literal
  text; subject-only matches are reported as bare records.
- `--kind <kind>` (repeatable) — keep only `intent`, `decision`, `rejected`,
  `constraint`, or `learned` evidence.
- `--commit <rev> --full` — one commit or reference with its complete message
  and note.
- `--locality exact|nearest|directory` — how far `--path` and `--changed`
  widen (default `exact`).
- `--prompts` — explicitly report the recorded user prompts that led to each
  commit. Plain recall includes them automatically when
  `gitflow.prompts.enabled=true` (the default). When enabled, either form
  lazily records missing prompt provenance in `refs/notes/prompts`; when
  disabled, plain recall omits prompts and this explicit flag only reads
  already-stored notes without deriving new records. Prompt output is capped
  per prompt; `--commit <rev> --prompts --full` lifts the cap.
- `--authorship` — explicitly report the AI models recorded for each commit as
  `model:` lines. Plain recall includes authorship automatically when
  `gitflow.authorship.mode=notes` (the default) or `coauthor`. In `notes` mode,
  either form lazily records missing model records in `refs/notes/authorship`;
  in `coauthor` mode public `Co-authored-by` trailers are reported without
  writing notes. With `gitflow.authorship.mode=none`, plain recall omits
  authorship and this explicit flag only reads already-stored notes or trailers
  without deriving new records. Commit models come from a participant
  registration whose session matches the caller, `gitflow.authorship.model`, or
  OpenCode sessions.
- `--format json` — structured records with `matched_by` provenance,
  reachability, evidence source and kind, and a coverage object. Check
  `coverage.truncated` and the omitted counts instead of assuming a complete
  result.

Run `git flow recall -h` for the option summary or `--help` for the full
help.

## Reading the Output

The header reports the branch, HEAD, changed-path count, and returned commit
count. The `coverage:` line names the mode (`branch mode` for the default
briefing, `query mode` for any selector or filter), how many candidates were
examined, and how many refs were searched. A `selection:` line appears when
the default briefing found no branch anchor.

Records and messages are ordered from the most recent change to the past. A
commit record's `updated_at` (and displayed timestamp) is the latest of its
commit time and its note's last update time, so a recently updated planning note
on an older anchor appears before older history. JSON records also retain the
commit's own `timestamp`. Bounded output and `--limit` keep the newest entries
and omit older ones.

Each record carries:

- **Match reasons** — how the commit was selected, for example `file:<path>`,
  `directory:<path>`, `ancestor-directory:<dir>`, `changed:file:<path>`,
  `scope:<term>`, `path-scope:<term>`, `branch:anchor`, `branch:recent`,
  `commit:<rev>`, or `search:history`. A commit can match several ways, and a
  reason does not mean every evidence paragraph applies to the queried target;
  judge each paragraph against its source commit.
- **Reachability** — `current_branch`, `other_refs`, `both`, or
  `unreferenced`, so context from other branches is identifiable at a glance.
- **Evidence blocks** — `body/<kind>:` for labelled commit-body paragraphs,
  `note/<kind>:` for the same labels in notes, `note/context:` for note
  headings and unlabelled prose, `review/context:` for dated review records,
  and `commit/context:` for the complete message under `--full`. Review
  records include their `Reviewed commit:` and `Recorded:` metadata and stay
  separate from planning evidence; `--kind` does not select review records,
  while `--search` still matches their text. Treat review findings as an
  assessment of that specific reviewed revision, not as settled branch
  intent.

A `truncated: N commit records omitted ...` footer means the output budget
(default 12,000 bytes) cut records. Narrow the query or raise `--max-bytes`
(`0` disables it); do not treat a truncated result as complete. `--limit`
bounds records separately and reports omissions.

## Extract Context

The command labels the context kinds. Apply these rules when synthesizing:

**Revisions.** A statement can be replaced on the same anchor without a hash;
`supersedes: <short-hash>` locates an earlier commit when one is needed.
Apply explicit revisions wherever they appear. Replace only the named
statement, never the entire commit or note. If the target is ambiguous,
report the conflict instead of dropping either statement. Notes record past
agreement; the user's current direction governs the requested work.

**Planning notes.** Note headings and prose carry settled expectations,
revisions, and open questions. Keep open questions and assumptions distinct
from current decisions.

Group evidence by commit (chronological order, most recent first) and by kind for synthesis.

## Default Mode (no arguments)

`git flow recall` reports the current branch's commits after its branch-note
anchor, with the anchor's note evidence included and the anchor labelled
`branch:anchor`. Both anchor subjects — the current
`docs(git): note anchor for branch <branch>` and the legacy
`docs(note): branch <branch> initial commit` — are found automatically in
first-parent history. Without an anchor, the briefing covers up to the latest
20 first-parent commits and the output says so. The briefing covers the
current branch only; a scope or path query widens across all refs and reports
reachability. Pending coordination messages for the current branch, including
local notes and already-fetched external notes attached to earlier branch
commits, appear in the output's `messages` section with reply/delete commands.
External message notes require an explicit `git flow messages pull` or `sync`
before recall can show them; recall never fetches message notes itself.

Support the briefing with:

- `git status --short --branch` — dirty state and ahead/behind counts. For a
  topic branch, identify its start branch from repository configuration or
  known branch history; with git-flow, consult the topic type's start point
  in `git flow config list`. The production branch and the tracking branch
  are not reliable substitutes. If the start branch is unknown, report recent
  history without an ahead-of-base count.
- `git diff` and `git diff --cached` — read relevant uncommitted changes, not
  just summaries. `git flow recall --changed` surfaces commits that touched
  the currently changed paths but does not show diffs.
- `git flow recall --commit <anchor> --full` — the complete planning note when
  the extracted paragraphs are not enough.

### Synthesis

**Signal density over narrative flow.** The output should be compact,
scannable, and grounded entirely in what the commits and diffs show. Every
line should be actionable information. No fluff, no conversational padding.

#### On a topic branch

Lead with the branch state and the last settled intent from its note, if
available. Report what changed since and flag material disagreement with the
current request or work in progress. Even a branch without change commits can
have relevant planning context.

Example output:
```
Branch: feat/google-oauth (4 commits ahead of main, unstaged changes in tests/)

Active intent: Add Google as first social login provider. GitHub and Apple to follow.
Approach: passport.js with /api/auth/callback/:provider convention.
Rejected: auth0-sdk — session model incompatible with redis store.
Constraints:
  - Redis session TTL 24h, tokens must refresh within window
  - Callback routes must follow existing :provider pattern
Learned: passport-google needs explicit offline_access scope for refresh tokens.
In progress: Integration tests for callback handler (unstaged).
```

Priority order:
1. Active intent (what we're building and why)
2. Current approach (decisions made)
3. Rejected approaches (what NOT to re-explore — critical)
4. Constraints (hard boundaries)
5. Learnings (things that save time)
6. In-progress work (unstaged/staged changes)

If intent evolved during the branch (a pivot), show both the original and
current intent to make the pivot visible.

#### On a base branch or when the start ref is unknown

Synthesize recent work by area. Surface active constraints and learnings that
apply broadly, and mention relevant uncommitted changes.

```
Recent project activity:

Auth: OAuth provider framework merged. Google working, GitHub and Apple planned.
  - Rejected auth0-sdk (session model incompatible with redis store)
  - Constraint: redis session TTL 24h, tokens must refresh within window

Payments: Multi-currency support shipped (USD, EUR, GBP).
  - Per-transaction currency, not account-level
  - Constraint: Stripe locks currency at PaymentIntent creation
  - Learned: presentment ≠ settlement currency in Stripe
```

#### When there are no contextual commits at all

If the history contains conventional commits but no contextual paragraphs or
legacy action lines, **still produce useful output** from what exists:

```
Branch: main (no contextual commits found in recent history)

Recent activity (from commit subjects):
  - auth: 6 commits (OAuth implementation, middleware updates) — 2 days ago
  - payments: 4 commits (currency handling, Stripe integration) — last week
  - tests: 3 commits — last week
  - config: 2 commits

Most recent: feat(auth): implement Google OAuth provider

The local history does not record the reasons for these changes.
```

### Guidelines

- **Dense over conversational.** Every line should carry information. No "Here's what's been happening" or "Let me tell you about."
- **Grounded in data.** Only report what the evidence blocks, match reasons, commit subjects, and diffs actually show. Do not infer, speculate, or fill gaps.
- **Surface rejections prominently.** Rejected approaches are the highest-value signal — they prevent wasted exploration.
- **Group by scope when multiple scopes exist.** On the default branch with broad history, organize by domain area rather than chronologically.
- **Match the invocation.** In an explicit briefing, report what the user asked to recall. When recalling context during a task, use it to continue the task.
- **Scale to the data.** If there are 2 contextual commits, the output is 3-4 lines. If there are 20, it's a few grouped paragraphs. Never pad thin data into a long output.

---

## Path Query (`recall <path>`)

`git flow recall --path <path>` recovers context for a file or directory:

- File paths follow renames, including deleted files; directory paths search
  recursively but do not follow directory renames.
- Paths are resolved relative to the caller and searched as
  repository-relative paths; each `--path` is resolved independently.
- `--locality nearest` also searches the path's immediate containing
  directory; `--locality directory` searches every ancestor below the
  repository root. Widening never adds the repository root, and a path with
  no history yields no commits — it never falls back to repository-wide
  results.

Start at `exact`; widen with `nearest` (or `directory` for an area overview)
when the result is empty or thin. Combine selectors to tie context to one
target, for example
`git flow recall --path src/auth.rs --scope auth --kind rejected --kind constraint`.

When the active branch's planning note covers the queried path, read it with
the default briefing or `git flow recall --commit <anchor> --full`; an empty
anchor touches no files, so a path query alone will not surface it.

### Output

Group by type (`constraint`, `rejected`, `learned`, `decision`, `intent`).
Attach `<short-hash> (<relative-age>)` to every entry so the reader can judge
staleness against recent changes.

---

## Scope Query (`recall <scope>`)

`git flow recall --scope <scope>` targets a topic across all refs. Scope
matching checks conventional-commit scopes (`feat(auth): ...`), legacy scoped
context labels (`rejected(score-inversion): ...`), and paths containing the
scope term, so `auth` also surfaces `auth-tokens` and `auth-library` work.

- The selection already ties context to the requested scope; do not require
  the label itself to contain the scope.
- If the scope maps to a known path that does not contain the scope name, add
  that path explicitly: `git flow recall --path <path> --scope <scope>`.
- To read a topic's planning note that the scope does not surface, find its
  anchor with `git flow recall --search "note anchor for <topic>"` and read it
  with `git flow recall --commit <hash> --full`.
- When the active branch's planning note covers the requested scope, read it
  with the default briefing or `--commit <anchor> --full`.

### Output

Group by action type, chronological within each group. Show which matching
subject scopes were found (and legacy sub-scopes where present).

Example (`recall auth`):
```
Scope: auth (also found: auth-tokens, auth-library)

intent:
  - social login starting with Google, then GitHub and Apple
  - original session approach incompatible with redis cluster setup

decision:
  - passport.js over auth0-sdk for multi-provider flexibility
  - JWT with short expiry + refresh token pattern

rejected:
  - auth0-sdk — locks into their session model, incompatible with redis store
  - auth-sessions — redis cluster doesn't support session stickiness needed by passport sessions

constraint:
  - callback routes must follow /api/auth/callback/:provider pattern per existing convention
  - redis 24h TTL means tokens must refresh within that window

learned:
  - passport-google needs explicit offline_access scope for refresh tokens
  - redis-cluster session affinity requires sticky sessions at load balancer level — too invasive
```

If no matches are found, say so plainly and suggest checking the scope name.

---

## Action+Scope Query (`recall <action>(<scope>)`)

`git flow recall --scope <scope> --kind <action>` keeps one context type
(`intent`, `decision`, `rejected`, `constraint`, `learned`) across full
history. This covers both current labelled paragraphs such as `rejected:` and
legacy action lines such as `rejected(score-inversion): ...`.

Example (`recall rejected(auth)`):
```
rejected(auth) across history:

  - auth0-sdk — locks into their session model, incompatible with redis store
    from: feat(auth): implement Google OAuth provider

  - auth-sessions — redis cluster doesn't support session stickiness needed by passport sessions
    from: refactor(auth): switch from session-based to JWT tokens
```

If no matches are found, say so plainly.

---

## Proactive Usage

Before modifying an unfamiliar file or directory, or before making a
significant decision in any scope area, check past context first:
`git flow recall --path <path> --locality nearest` for the path, or
`git flow recall --scope <scope> --kind rejected` (and `--kind constraint`,
`--kind learned`) for the scope.

Check whether a previous rejection still applies before re-proposing the
same approach. If changing course requires a material product decision,
explain the earlier rejection and what changed when discussing it with the
user.

Similarly, check constraint and learned context before proposing an approach that might violate a known boundary or repeat a discovered pitfall.

This check is lightweight and should become habitual for any scope you're actively working in.
