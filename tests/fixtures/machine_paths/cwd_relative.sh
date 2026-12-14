#!/usr/bin/env bash
# FIXTURE — must be caught: cwd-relative derivation. It looks like a derivation and resolves
# against wherever the caller stands, not against the checkout.
set -uo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
cd "$HERE/.." || exit 2
