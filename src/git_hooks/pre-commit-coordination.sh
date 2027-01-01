#!/bin/sh
# git-flow coordination hook (managed by 'git flow agents hook install')
# The installer records the absolute git-flow executable next to this hook so
# Git never resolves a different executable from PATH.
executable=""
if [ -r "$0.git-flow-executable" ]; then
  IFS= read -r executable < "$0.git-flow-executable" || true
fi
exec "$executable" hook pre-commit-coordination pre-commit.pre-git-flow-coordination "$0" "$@"
