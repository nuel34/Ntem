#!/usr/bin/env bash
# Tries the music controls with stand-in players, on a bus of its own.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
if [ -z "${NTEM_PLAYERS_TEST:-}" ]; then
    NTEM_PLAYERS_TEST=1 exec timeout 120 dbus-run-session -- "$0"
fi
# One program each, so that the one that hangs holds up no other.
for player in songs film stuck; do
    python3 "$here/players.py" "$player" &
done
sleep 1
cargo test -p ntem --locked -- --ignored --exact media::tests::finds_and_controls_players
