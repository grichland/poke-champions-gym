#!/usr/bin/env bash
# Run on the main machine (Git Bash) from the repo root: copy the committed state of master to the second
# build machine. Uncommitted changes are not sent. The remote copy is overwritten to match.
set -euo pipefail
HOST=USER@LAPTOP_HOST
OPTS=(-i "$HOME/.ssh/id_ed25519" -o IdentitiesOnly=yes -o BatchMode=yes -o ConnectTimeout=8)
REMOTE=${LAPTOP_ROOT:?set LAPTOP_ROOT}
bundle="$(mktemp -d)/champions-gym.bundle"
git bundle create -q "$bundle" master
scp -q "${OPTS[@]}" "$bundle" "$HOST:$REMOTE/champions-gym.bundle"
scp -q "${OPTS[@]}" tools/laptop/laptop_sync.cmd "$HOST:$REMOTE/champions-gym-sync.cmd"
ssh "${OPTS[@]}" "$HOST" "${REMOTE//\//\\}\\champions-gym-sync.cmd"
rm -f "$bundle"
