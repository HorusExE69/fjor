# Source this file in each terminal on a 42 workstation: `. tools/env-42.sh`
GOINFRE_ROOT="/goinfre/${USER}/fjor-dev"
export RUSTUP_HOME="$GOINFRE_ROOT/rustup"
export CARGO_HOME="$GOINFRE_ROOT/cargo"
export CARGO_TARGET_DIR="$GOINFRE_ROOT/target"
export PATH="$CARGO_HOME/bin:$PATH"
