#!/usr/bin/env python3
"""Captures ONLY a specific Fjør window by PID (after waiting at least 3 s).

Uses `xprop` + `xwd` with a pure-Python PNG encoder so it works on 42 workstations
without `xdotool` or ImageMagick. Never captures the full screen or any other window.
Usage: python3 tools/dev/screenshot.py <pid> <output.png>
"""

import re
import struct
import subprocess
import sys
import time
import zlib


def find_x11_window_for_pid(pid: int) -> str | None:
    out = subprocess.check_output(["xprop", "-root", "_NET_CLIENT_LIST"], text=True)
    for wid in reversed(re.findall(r"0x[0-9a-fA-F]+", out)):
        try:
            prop = subprocess.check_output(
                ["xprop", "-id", wid, "_NET_WM_PID"],
                text=True,
                stderr=subprocess.DEVNULL,
            )
            match = re.search(r"=\s*(\d+)", prop)
            if match and int(match.group(1)) == pid:
                return wid
        except subprocess.CalledProcessError:
            pass
    return None


def xwd_to_png(xwd_bytes: bytes, out_path: str) -> None:
    fields = struct.unpack(">20I", xwd_bytes[:80])
    header_size, file_ver, _, _, width, height, _, byte_order = fields[:8]
    bpp, bytes_per_line = fields[11], fields[12]
    ncolors = fields[19]
    if file_ver != 7 or bpp not in (24, 32):
        raise RuntimeError(f"Unsupported XWD format (ver={file_ver}, bpp={bpp})")

    pixel_offset = header_size + ncolors * 12
    step = bpp // 8
    rows = bytearray()
    for y in range(height):
        rows.append(0)
        row_start = pixel_offset + y * bytes_per_line
        row = xwd_bytes[row_start : row_start + width * step]
        if byte_order == 0:
            for x in range(0, width * step, step):
                rows.append(row[x + 2])
                rows.append(row[x + 1])
                rows.append(row[x])
        else:
            for x in range(0, width * step, step):
                rows.append(row[x + 1])
                rows.append(row[x + 2])
                rows.append(row[x + 3])

    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(rows), 3))
        + chunk(b"IEND", b"")
    )
    with open(out_path, "wb") as handle:
        handle.write(png)


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit("Usage: python3 tools/dev/screenshot.py <pid> <output.png>")
    pid = int(sys.argv[1])
    out_path = sys.argv[2]

    # Wait at least 3 seconds after launch as required by STYLE_PROMPT.md.
    time.sleep(3.0)

    wid = find_x11_window_for_pid(pid)
    if not wid:
        sys.exit(f"Could not locate visible X11 window for PID {pid}.")

    xwd_bytes = subprocess.check_output(["xwd", "-id", wid])
    xwd_to_png(xwd_bytes, out_path)
    print(f"Captured Fjor window {wid} (PID {pid}) -> {out_path}")


if __name__ == "__main__":
    main()
