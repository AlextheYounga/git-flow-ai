# Git Planning

Plan with the user in conversation. When a durable record is needed and the
task and mode allow writes, use `refs/notes/commits` instead of planning files.
In review or read-only planning, read available history and discuss findings
without creating branches or commits or writing notes. If there is no Git
repository, plan in conversation.

## Establish shared meaning

Use the recall reference (`references/recall.md`) to recover relevant intent,
constraints, decisions, and learnings before proposing a direction or resuming
work.

Use the current request and existing guarantees to establish the expected
outcome. If materially different interpretations remain, describe the
choice in the user's terms and ask about the outcome or guarantee that
differs. Investigate open questions and continue unaffected work.

Use a product scenario when it would expose a misunderstanding: name a
real workflow, what the user does or encounters, and what they can observe.
Choose scenarios that would reveal whether the user's goal was actually
met. Record the agreed expectation separately from any evidence that it
works.

A clear implementation request is enough to proceed within its scope; do
not ask for a second approval of the plan or scenarios. Agreement on an
outcome in a discussion does not by itself authorize implementation or Git
writes. A clear, routine fix can be verified and committed without a
standalone planning note.

## Choose the commit

- For branch-wide intent and decisions, reuse the active branch's anchor.
  Run `git flow recall`; the anchor commit is labelled `branch:anchor`, and
  both current and legacy anchor subjects are found automatically. To look up
  an older or differently named anchor, use
  `git flow recall --search "note anchor for branch <branch>"`. If there is
  no anchor, reuse an existing commit that clearly owns the decision when one
  is available.
- For reasoning specific to a change, use its commit body via the
  `contextual-commits` skill. If a verified, non-obvious discovery comes later,
  append it to that commit's note under `refs/notes/commits` as
  `contextual-commits` describes.
- Create an empty anchor only when a durable record is needed before a
  suitable commit will exist. `git flow <type> start` creates a note-anchor
  commit by default (skip it with `--no-note`, force it with `--note`);
  follow `SKILL.md` for branch setup. If an anchor is needed on an existing
  branch, keep staged changes out of it:
  `git commit --allow-empty --only -m "docs(git): note anchor for branch <branch>"`.
  For a topic without its own branch, look it up with
  `git flow recall --search "note anchor for <topic>"` before creating a
  `docs(git): note anchor for <topic>` anchor on the development branch
  allowed by the repository.
- Start prints a note-anchor reminder when it creates an anchor. Finish reminds
  only when the anchor note is missing or whitespace-only, and warns without
  blocking if the note cannot be read. Ordinary commits also print a reminder
  when a known agent harness is detected and the branch already has a planning
  note; respond by updating the note with genuinely supported context, not by
  inventing content.

## Write the note

Record settled intent and material decisions with their reasons while fresh.
Keep any unresolved question or assumption that affects the next decision
under `## Open questions`, distinct from agreed expectations and verified
findings. Record rejected alternatives when their reasons would prevent
repeating work.

Give the note one Markdown `#` title. Use `##` sections where they help.
Start labelled prose paragraphs at the beginning of a line, separated by
blank lines, using `intent:`, `decision:`, `rejected:`, `constraint:`, or
`learned:` as appropriate. Include the condition or evidence behind a
`learned:` entry. For example:

```markdown
# Preview configuration imports

intent: Let operators see what an import will change before they apply it.

constraint: A preview leaves the active configuration untouched.

## Expected behavior

Given an active configuration, previewing an import lists only settings it
would add, change, or remove. Reading the active configuration afterward
returns the same settings.
```

Use `git flow notes add` rather than assembling `git notes` commands and
labels by hand. Target the active branch's anchor with `--branch`, or supply
the target commit's hash with `--commit <hash>` when the note belongs to a
specific change. Record structured reasoning as it settles:

```sh
git flow notes add --branch --kind decision --message "Keep previews non-destructive."
git flow notes add --commit 084f5fe --kind learned --message "Reading the active configuration normalizes defaults."
```

For longer planning notes, headings, or open questions, pass Markdown on
stdin:

```sh
git flow notes add --branch <<'EOF'
# Preview configuration imports

## Open questions

Should skipped settings explain why?
EOF
```

The command creates the note if absent, preserves existing content, and
separates entries with a blank line. Do not add a second top-level title when
extending an existing note. Read the same note back with
`git flow notes view <hash> --raw` after writing.

## Record reviews

Use `git flow notes review` for an assessment of a branch or commit state.
Reviews are dated records tied to the reviewed revision, separate from planning
decisions; do not write them as `intent:`, `decision:`, or other planning
labels. Read review Markdown from stdin and target the branch anchor with
`--branch` or a specific commit with `--commit`. The reviewed commit defaults
to `HEAD`; pass `--reviewed <REV>` when reviewing an earlier state:

```sh
git flow notes review --branch --reviewed 084f5fe <<'EOF'
## Findings

- Preview can leave stale values.

## Scope

Reviewed the preview workflow and its functional tests.
EOF
```

Several reviews accumulate as separate records without replacing prior
planning content. `git flow recall` reports them as `review/context` evidence,
not as settled planning kinds, and `git flow notes view <hash> --raw` shows the
complete note including review metadata.

## Record what changed

Current user direction governs the requested outcome within the task's
permissions. A note records what was previously settled. If evidence calls
for a material change in agreed behavior and the current request does not
settle it, resolve that point with the user before implementing it.

Record the reason and the new decision, and name or quote the specific
statement it replaces. If it lives on another commit, also give
`supersedes: <short-hash>` in the same paragraph. Preserve the original
record and leave unrelated entries in effect. If the note has a summary of
current intent, update it without deleting the earlier reasoning. For
example, on the same anchor:

```markdown
decision: Include unchanged settings in the preview, marked as unchanged.
The user confirmed that reviewers need to tell an unchanged setting from
one the import skipped. Replaces "previewing an import lists only settings
it would add, change, or remove" in Expected behavior. The guarantee that a
preview leaves settings untouched still applies.

## Open questions

Should the preview also explain why a setting would be skipped? That is not
part of the settled expectation yet.
```

At handoff or completion, record any material gap between the agreed
outcome and what was delivered or verified, including what remains open.
When resuming, use the recall reference and read the relevant notes against
the current request and the state of the work.

Notes are local unless the repository explicitly shares their ref. Ordinary
push and fetch do not share them, and a commit rewritten by squash or rebase
may lose its association with a note. Keep commit bodies understandable
without notes. Carry durable reasoning into a squash commit when applicable
and flag missing context that affects a handoff. Transfer notes only through
an authorized repository workflow (`git flow notes push/pull/sync` transfers
`refs/notes/commits` on demand).
