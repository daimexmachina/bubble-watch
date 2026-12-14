#!/usr/bin/env bash
# FIXTURE — must be caught: deriving the repo from the caller's cwd.
set -uo pipefail
REPO="${REPO:-$(pwd)}"
cd "$REPO" || exit 2
