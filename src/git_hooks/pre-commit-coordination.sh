#!/bin/sh
# git-flow coordination hook (managed by 'git flow agents hook install')
# The installer records the absolute git-flow executable next to this hook so
# Git never resolves a different executable from PATH.
executable=""
if [ -r "$0.git-flow-executable" ]; then
  IFS= read -r executable < "$0.git-flow-executable" || true
fi
if [ -n "$executable" ] && [ -f "$executable" ] && [ -x "$executable" ]; then
  exec "$executable" hook pre-commit-coordination pre-commit.pre-git-flow-coordination "$0" "$@"
fi
original="$(dirname "$0")/pre-commit.pre-git-flow-coordination"
if [ -x "$original" ]; then
  "$original" "$@" || exit $?
fi
exit 0
