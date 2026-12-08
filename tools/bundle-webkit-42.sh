#!/usr/bin/env sh
# Runs inside the Ubuntu 22.04 Docker builder after `cargo build --release` to
# bundle WebKitGTK 4.1 + libsoup3 libraries and helper processes alongside `fjor`
# so 42 machines (which ship webkit2gtk-4.0) run `fjor` with zero sudo.
set -eu

OUT_LIB="/cache/bundle-42/lib"
BIN_PATH="/cache/target-ubuntu22/release/fjor"

rm -rf "$OUT_LIB"
mkdir -p "$OUT_LIB/webkit2gtk-4.1"

# Patch `fjor` itself with literal $ORIGIN/lib RPATH.
patchelf --set-rpath '$ORIGIN/lib' "$BIN_PATH"

copy_if_present() {
    for file in "$@"; do
        if [ -e "$file" ] || [ -L "$file" ]; then
            cp -a "$file" "$OUT_LIB/"
        fi
    done
}

copy_if_present \
    /usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so* \
    /usr/lib/x86_64-linux-gnu/libjavascriptcoregtk-4.1.so* \
    /usr/lib/x86_64-linux-gnu/libsoup-3.0.so* \
    /usr/lib/x86_64-linux-gnu/libnghttp2.so* \
    /usr/lib/x86_64-linux-gnu/libpsl.so* \
    /usr/lib/x86_64-linux-gnu/libwoff2*.so* \
    /usr/lib/x86_64-linux-gnu/libharfbuzz-icu.so* \
    /usr/lib/x86_64-linux-gnu/libhyphen.so* \
    /usr/lib/x86_64-linux-gnu/libmanette-0.2.so* \
    /usr/lib/x86_64-linux-gnu/libenchant-2.so* \
    /usr/lib/x86_64-linux-gnu/libwebpdemux.so*

cp -a /usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/* "$OUT_LIB/webkit2gtk-4.1/"

for bin in "$OUT_LIB"/webkit2gtk-4.1/WebKit*Process; do
    if [ -f "$bin" ]; then
        patchelf --set-rpath '$ORIGIN/..' "$bin"
    fi
done

for lib in "$OUT_LIB"/libwebkit2gtk-4.1.so.0* "$OUT_LIB"/libjavascriptcoregtk-4.1.so.0* "$OUT_LIB"/libsoup-3.0.so.0*; do
    if [ -f "$lib" ] && [ ! -L "$lib" ]; then
        patchelf --set-rpath '$ORIGIN' "$lib"
    fi
done

# Rewrite the two compiled-in Ubuntu libexec paths in our bundled libwebkit2gtk-4.1.so.0
# to relative `lib/webkit2gtk-4.1` so the bundle works relocatably on 42 workstations.
python3 - "$OUT_LIB/libwebkit2gtk-4.1.so.0" << 'PY'
import os, sys

real_so = os.path.realpath(sys.argv[1])
data = bytearray(open(real_so, "rb").read())
for old, new in [
    (b"/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/injected-bundle/\x00", b"lib/webkit2gtk-4.1/injected-bundle/"),
    (b"/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1\x00", b"lib/webkit2gtk-4.1"),
]:
    padded = new + b"\x00" * (len(old) - len(new))
    assert len(padded) == len(old)
    data = data.replace(old, padded)
open(real_so, "wb").write(data)
PY
