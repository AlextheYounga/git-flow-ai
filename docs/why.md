# Why git-flow-ai?

## You were always using a memory system

You are using a memory system right now. It's under your fingers. Every commit is a
record with an author, a date, a checksum, and copies on every clone. It is
distributed by default, integrity-checked by construction, and it travels with the
code it explains. Nothing else in your toolchain makes all three of those claims.

What went missing was the writing. Commit messages shrank into change-logs because we
imagined the only reader was a reviewer on a merged PR. Write for an audience that has
left the room, and soon you are writing to no one. The repository became a memory that
nobody addressed.

Then agents arrived and read all of it while understanding none of the framing. A
workaround looks like a pattern. A one-time migration looks like house style. A
settled decision looks like it was never made. Humans papered over that gap with
tacit context; agents have none, so they re-litigate decisions at full confidence.

The remedy is not a second memory bolted to the side of the repository. Sidecar memory
drifts: a note pointing at code that has since moved is a claim with no custody chain.
A labelled paragraph inside the commit that changed the file cannot lie about when and
why — it is pinned to the diff by construction. So the work is smaller than "document
everything". Write the reasons into the memory you already ship, and make them
findable by need. git-flow-ai adds two things on top of plain Git: labels, so the
memory gets written for the reader who now exists, and recall, so it is retrieved by
what the next person actually knows — the file they are changing.

## Would you simplify this code?

Starting a topic branch used to hang on some Linux desktops. The branch was already
there. The terminal had printed the starter prompt. Sometimes the command only
finished when the user touched something else.

The culprit was the clipboard helper. Its foreground process finished, but a
background process kept the error stream open. Waiting for all the output meant
waiting for that background process to let go of the clipboard.

There's a tempting fix. Discard the error stream.

That stops the wait. It also throws away the diagnostic a user needs when copying
actually fails. The implementation waits for the direct child and reads the error
stream only on failure. The extra branch in the code preserves a useful warning.

[Read the original decision](https://github.com/AlextheYounga/git-flow-ai/commit/f0e48572206af367cba7eb0850b5ed1fad753b2a),
or try it in a checkout of git-flow-ai containing that commit, with the CLI
installed:

```sh
git flow recall --commit f0e48572206af367cba7eb0850b5ed1fad753b2a --full
```

The commit records the symptom, what the developer learned about the operating
system, the chosen fix, the rejected alternative, and the behaviour users still
depend on. A future maintainer can challenge the decision without first reproducing
the whole investigation.

Of course, we just handed you the commit ID. In everyday work, the hard part is
finding it.

```sh
git flow recall --scope start --kind rejected
```

Look for the clipboard decision among the results. The `start` scope is in the
original commit subject. A file path works too, even when the person investigating
has never heard of that scope.

## Start with a file you know

Imagine you're changing how a service handles login sessions. Substitute a path from
your own repository.

```sh
git flow recall --path src/auth/session.rs --kind rejected
git flow recall --path src/auth/session.rs --locality nearest --kind constraint
```

The first query stays with the file. The second includes its containing directory,
which can help when the file is new. Check why each result matched and which branch
history contains it. A nearby commit may describe a different feature. A rejected
design may make sense again if the deployment model has changed.

An empty result means the query found no matching evidence in the available history.
Someone may still have tried the idea.

## Leave a useful answer for the next person

The memory only works if someone writes to it. When a change involves a real
tradeoff, give that tradeoff a label so another agent can find it. Here's an
illustrative commit body.

```text
feat(auth): store revocable sessions in SQLite

intent: Let an administrator revoke access before the next request.

constraint: The service must run on a single host without a separate cache.

rejected: Redis would add a service to deploy and monitor. Revisit this
if multiple application hosts need to share sessions.
```

That last sentence matters. It tells a future engineer when to reopen the question.
Routine changes can stay brief.

Sometimes the investigation ends without a code change. On a topic with a planning
anchor, leave the result on the branch.

```sh
git flow notes add --branch --kind learned --message "The importer retries a batch
after a timeout. Keep duplicate delivery in the acceptance scenario."
```

This writes a Git note locally. Use the [notes workflow](reference.md#notes) to share
it. A directly edited file and a branch planning note have different scopes.
Put file-specific reasoning in the commit that changes the file when possible.

## Hand off a branch mid-task

A second agent can pick up the branch in a fresh session.

```sh
git flow status
git flow recall
```

Status describes the checkout, branch relationships, planning context and locally
visible coordination work. Plain recall includes the anchor note and subsequent
branch commits when an anchor exists. Without one, it reports a bounded first-parent
history. The incoming agent can now identify the objective, inspect the diff and ask
about a specific decision.

For concurrent work, [detected worktree activity and messages](reference.md#agent-coordination)
help people and agents discover each other and flag overlap. Detection is local to a
clone and uses recent worktree evidence plus process/session evidence, not routine
registration. Messages can be synchronized separately. A message is advisory, and
resolving it applies to the recipient identity across sessions. Two agents can still
edit the same file.

## Two agents, one contract

The coordination above is not a sketch; it is the tool's own test history. In
one trial, two agents took the two halves of a discount feature in separate
worktrees. Their briefs described the code and said nothing about Git Flow,
messages, or each other. Both found the bundled skill anyway, and used it.

The checkout agent proposed the contract first: the shared discount field,
its valid range, and how to round. The orders agent agreed ten seconds later,
claimed the shared docs file, and asked the other agent to leave it alone.
The whole exchange took under a minute. Each side implemented against the
agreed format; the docs file was changed by exactly one of them, as agreed.
The branches merged cleanly, and the combined suite — twelve tests — passed.

One message arrived after its recipient had finished. It stayed pending on
that branch for the next reader, which is what a mailbox attached to a branch
should do.

Two honest footnotes. The shared filesystem was still a channel: the checkout
agent also read the other worktree's in-progress diff directly. And a single
run does not prove that messages alone prevent conflicts — it shows two
agents with no brief-level reason to look for each other reaching an
agreement through them in under a minute.

The trials also shaped how messages are delivered. In an earlier run, an
agent sent a contract message the other never read; that agent coordinated by
reading the sender's branch directly — and, on its own, reverted a docs edit
to avoid a collision it could see coming — while the message sat unresolved.
Agents do not reliably run extra bookkeeping commands, but they always run
git commit. So pending message bodies now surface in commit output. In the
next trial, a message sent after the recipient's last inbox check appeared in
its next commit, and the recipient replied and resolved it without running
the inbox command again.

## Where should a decision live?

| If the next person needs to know… | Put it here |
| --- | --- |
| Which convention applies today | A maintained instruction such as AGENTS.md |
| Why a change was made or rejected | The relevant commit body |
| What the branch is trying to accomplish | Its planning note |
| What a reviewer observed | A dated review record |
| Who needs to coordinate before proceeding | A message |
| Whether the guarantee still holds | A behavioral test |

An old implementation proves the pattern existed. It may have been a workaround, a
one-time migration or the best choice under an assumption that has since expired. The
history helps you tell those cases apart. Current requirements and observed behavior
still decide what to do.

## What travels with the code?

A sidecar memory has to be told when the code moved. The commit cannot drift:
changing the file and recording the reason happen in the same operation, under the
same checksum. That custody chain is why durable decisions belong here, and why this
page ships inside the repository instead of next to it.

Commit messages travel with the commits. Shared reasoning in Git notes requires notes
transfer, and a plain clone may be missing that context. The workflow provides
explicit notes synchronization and handles branch anchors during supported lifecycle
operations.

Optional prompt and model lookup currently uses local OpenCode, Pi, Claude Code, and Codex session data. Prompt
notes stay local under normal git-flow operations. Public coauthor trailers are a
separate choice. Plain recall works without prompt capture. Keep secrets out of
shared history and treat local prompt records as sensitive.

[Install and try it](../README.md#install). For the first experiment, pick one
decision you've already had to explain twice. Record why you made it, then see
whether a fresh agent can find it from the affected file alone.
