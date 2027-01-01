#!/bin/sh
# git-flow authorship hook (managed by 'git flow init')
# The installer records the absolute git-flow executable next to this hook so
# Git never resolves a different executable from PATH.
executable=""
if [ -r "$0.git-flow-executable" ]; then
  IFS= read -r executable < "$0.git-flow-executable" || true
fi
if [ -n "$executable" ] && [ -f "$executable" ] && [ -x "$executable" ]; then
  exec "$executable" hook pre-push pre-push.pre-git-flow "$0" "$@"
fi
input="$(mktemp "${TMPDIR:-/tmp}/git-flow-pre-push.XXXXXX")" || exit 1
trap 'rm -f "$input"' EXIT HUP INT TERM
cat > "$input"
original="$(dirname "$0")/pre-push.pre-git-flow"
if [ -x "$original" ]; then
  "$original" "$@" < "$input" || exit $?
fi
"$executable" messages pre-push < "$input"
