#!/usr/bin/env sh
# Syncs the local Fjør workspace to ssh gaming (~/TEMP/fjor) and runs builds or tests.
#
# Usage:
#   sh tools/remote-build.sh check            # cargo check on fjor + protocol
#   sh tools/remote-build.sh check-renderer   # cargo check on renderer/ (optional Servo 0.8.0)
#   sh tools/remote-build.sh test             # fmt, clippy, cargo test on fjor + protocol
#   sh tools/remote-build.sh test-all         # test fjor + protocol + optional Servo renderer
#   sh tools/remote-build.sh release-42       # glibc-2.35 release build of fjor (+ Ubuntu 22.04 WebKitGTK 4.1 bundle) copied to this 42 PC
#   sh tools/remote-build.sh release-42-full  # also builds optional fjor-renderer (Servo)
set -eu

HOST="${FJOR_BUILD_HOST:-gaming}"
REMOTE_DIR="~/TEMP/fjor"
CACHE_DIR="~/TEMP/fjor-cache"
IMAGE_NAME="fjor-ubuntu22-builder:latest"
ACTION="${1:-test}"

sync_tree() {
    ssh -o BatchMode=yes "$HOST" "mkdir -p $REMOTE_DIR $CACHE_DIR/cargo $CACHE_DIR/target-ubuntu22 $CACHE_DIR/target-renderer-ubuntu22 $CACHE_DIR/bundle-42/lib/webkit2gtk-4.1"
    rsync -az --delete \
        --exclude '/target' \
        --exclude '/renderer/target' \
        --exclude '/protocol/target' \
        --exclude 'Cargo.lock' \
        --exclude '/.git' \
        --exclude '/graphify-out' \
        ./ "$HOST:$REMOTE_DIR/"
}

sync_tree

case "$ACTION" in
    check)
        ssh -o BatchMode=yes "$HOST" "cd $REMOTE_DIR && cargo check"
        ;;
    check-renderer)
        ssh -o BatchMode=yes "$HOST" "cd $REMOTE_DIR/renderer && cargo check"
        ;;
    test)
        ssh -o BatchMode=yes "$HOST" "cd $REMOTE_DIR && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && cd $REMOTE_DIR/protocol && cargo fmt --check && cargo test"
        ;;
    test-all)
        ssh -o BatchMode=yes "$HOST" "cd $REMOTE_DIR && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && cd $REMOTE_DIR/protocol && cargo test && cd $REMOTE_DIR/renderer && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test"
        ;;
    release-42|release-42-full)
        ssh -o BatchMode=yes "$HOST" "
            set -eu
            cd $REMOTE_DIR
            docker build -t $IMAGE_NAME -f tools/Dockerfile.ubuntu22 tools
            docker run --rm \
                -u \$(id -u):\$(id -g) \
                -e HOME=/tmp \
                -e CARGO_HOME=/cache/cargo \
                -e CARGO_TARGET_DIR=/cache/target-ubuntu22 \
                -v \$HOME/TEMP/fjor:/work \
                -v \$HOME/TEMP/fjor-cache:/cache \
                -w /work \
                $IMAGE_NAME \
                sh -eu -c 'cargo build --release && sh tools/bundle-webkit-42.sh'
            mkdir -p \$HOME/TEMP/fjor/target/release
            cp -f \$HOME/TEMP/fjor-cache/target-ubuntu22/release/fjor \$HOME/TEMP/fjor/target/release/fjor.new
            mv -f \$HOME/TEMP/fjor/target/release/fjor.new \$HOME/TEMP/fjor/target/release/fjor
        "
        if [ "$ACTION" = "release-42-full" ]; then
            ssh -o BatchMode=yes "$HOST" "
                set -eu
                docker run --rm \
                    -u \$(id -u):\$(id -g) \
                    -e HOME=/tmp \
                    -e CARGO_HOME=/cache/cargo \
                    -e CARGO_TARGET_DIR=/cache/target-renderer-ubuntu22 \
                    -v \$HOME/TEMP/fjor:/work \
                    -v \$HOME/TEMP/fjor-cache:/cache \
                    -w /work/renderer \
                    $IMAGE_NAME \
                    cargo build --release
                cp -f \$HOME/TEMP/fjor-cache/target-renderer-ubuntu22/release/fjor-renderer \$HOME/TEMP/fjor/target/release/fjor-renderer
            "
        fi
        mkdir -p target/release-42
        scp -q "$HOST:$CACHE_DIR/target-ubuntu22/release/fjor" target/release-42/fjor.new
        chmod +x target/release-42/fjor.new
        mv -f target/release-42/fjor.new target/release-42/fjor
        rsync -az --delete "$HOST:$CACHE_DIR/bundle-42/lib/" target/release-42/lib/
        if [ "$ACTION" = "release-42-full" ]; then
            scp -q "$HOST:$CACHE_DIR/target-renderer-ubuntu22/release/fjor-renderer" target/release-42/fjor-renderer
            chmod +x target/release-42/fjor-renderer
        fi
        echo "Copied 42-compatible release bundle to target/release-42/"
        ;;
    *)
        echo "Unknown action: $ACTION" >&2
        exit 2
        ;;
esac
