#!/usr/bin/env bash
# FIXTURE — must be caught: a $HOME default, in the form that reads as tidy.
set -uo pipefail
ROOT="${1:-${HOME}/workspace/bubble-watch/site}"
[ -d "$ROOT" ] || exit 2
