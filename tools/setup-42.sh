#!/usr/bin/env sh
# One-time setup on a 42 school workstation (no sudo, 15 GB home quota).
# Places rustup, cargo cache, and build outputs inside /goinfre, which is a local
# disposable cache; the installed fjor binary never depends on /goinfre.
set -eu

GOINFRE_ROOT="/goinfre/${USER}/fjor-dev"
mkdir -p "$GOINFRE_ROOT/rustup" "$GOINFRE_ROOT/cargo" "$GOINFRE_ROOT/target"

export RUSTUP_HOME="$GOINFRE_ROOT/rustup"
export CARGO_HOME="$GOINFRE_ROOT/cargo"
export PATH="$CARGO_HOME/bin:$PATH"

if ! command -v rustup >/dev/null 2>&1; then
    echo "Installing rustup (stable) into $GOINFRE_ROOT..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --no-modify-path --profile minimal --default-toolchain stable
fi

rustup component add rustfmt clippy
echo "Done. Source '. tools/env-42.sh' in each new terminal."
