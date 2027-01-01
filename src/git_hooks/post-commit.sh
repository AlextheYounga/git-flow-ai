#!/bin/sh
# git-flow authorship hook (managed by 'git flow init')
# The installer records the absolute git-flow executable next to this hook so
# Git never resolves a different executable from PATH.
executable=""
if [ -r "$0.git-flow-executable" ]; then
  IFS= read -r executable < "$0.git-flow-executable" || true
fi
if [ -n "$executable" ] && [ -f "$executable" ] && [ -x "$executable" ]; then
  exec "$executable" hook post-commit post-commit.pre-git-flow "$0" "$@"
fi
original="$(dirname "$0")/post-commit.pre-git-flow"
if [ -x "$original" ]; then
  "$original" "$@" || exit $?
fi
exit 0
