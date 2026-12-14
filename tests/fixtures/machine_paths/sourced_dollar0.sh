#!/usr/bin/env bash
# FIXTURE — must be caught: $0 is the CALLER's path when this file is sourced, so the derivation
# silently points at whatever tree sourced it. The fix is ${BASH_SOURCE[0]:-$0}.
set -uo pipefail
REPO="$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)"
cd "$REPO" || exit 2
