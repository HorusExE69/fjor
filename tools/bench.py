#!/usr/bin/env python3
"""End-to-end + micro benchmark suite for Fjor.

Measures real browser speed & memory against docs/DESIGN.md targets:
  1. Cold launch -> X11 window mapped (ms, median & p95)
  2. Cold launch -> real WebKitGTK DOM `load` beacon on local 127.0.0.1 fixture (ms)
  3. Live RSS memory: UI process (`fjor`) + full process tree including WebKit helpers (MiB)
  4. Single-instance URL handoff latency (`fjor <url>` -> running instance, ms)
  5. Core engine micro-benchmarks (`fjor --bench`: 50k adblock, 10k history, bangs, TOML, session)

Usage: python3 tools/bench.py [runs]
"""

import http.server
import json
import os
import re
import shutil
import socketserver
import statistics
import subprocess
import sys
import tempfile
import threading
import time


def find_binary() -> str:
    candidates = [
        os.environ.get("FJOR_BIN", ""),
        "target/release-42/fjor",
        "target/release/fjor",
        "target/debug/fjor",
    ]
    for path in candidates:
        if path and os.path.isfile(path) and os.access(path, os.X_OK):
            return path
    sys.exit("fjor binary not found; set FJOR_BIN or build release-42 first.")


def make_isolated_env(root: str) -> dict[str, str]:
    env = os.environ.copy()
    env["FJOR_CONFIG_DIR"] = os.path.join(root, "config")
    env["FJOR_STATE_DIR"] = os.path.join(root, "state")
    env["FJOR_DATA_DIR"] = os.path.join(root, "data")
    return env


def find_x11_window_for_pid(pid: int) -> str | None:
    try:
        out = subprocess.check_output(
            ["xprop", "-root", "_NET_CLIENT_LIST"],
            text=True,
            stderr=subprocess.DEVNULL,
        )
    except Exception:
        return None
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
        except Exception:
            pass
    return None


def read_rss_mib(pid: int) -> float:
    try:
        with open(f"/proc/{pid}/status", "r", encoding="utf-8") as f:
            for line in f:
                if line.startswith("VmRSS:"):
                    kb = int(line.split()[1])
                    return kb / 1024.0
    except OSError:
        pass
    return 0.0


def descendant_pids(root_pid: int) -> list[int]:
    children_map: dict[int, list[int]] = {}
    for entry in os.listdir("/proc"):
        if not entry.isdigit():
            continue
        pid = int(entry)
        try:
            with open(f"/proc/{pid}/status", "r", encoding="utf-8") as f:
                for line in f:
                    if line.startswith("PPid:"):
                        ppid = int(line.split()[1])
                        children_map.setdefault(ppid, []).append(pid)
                        break
        except OSError:
            continue
    result = [root_pid]
    stack = [root_pid]
    while stack:
        cur = stack.pop()
        for child in children_map.get(cur, []):
            result.append(child)
            stack.append(child)
    return result


def run_micro_bench(binary: str, runs: int) -> dict[str, float]:
    samples = []
    with tempfile.TemporaryDirectory(prefix="fjor-micro-") as tmp:
        env = make_isolated_env(tmp)
        for _ in range(runs):
            proc = subprocess.run(
                [binary, "--bench"],
                env=env,
                capture_output=True,
                text=True,
                check=True,
            )
            for line in proc.stdout.splitlines():
                if line.startswith("JSON:"):
                    samples.append(json.loads(line[5:]))
                    break
    return {
        "adblock_50k_lookup_us": statistics.median(s["adblock_50k_lookup_us"] for s in samples),
        "history_10k_search_ms": statistics.median(s["history_10k_search_ms"] for s in samples),
        "bang_resolve_us": statistics.median(s["bang_resolve_us"] for s in samples),
        "config_preset_parse_us": statistics.median(s["config_preset_parse_us"] for s in samples),
        "session_serialize_us": statistics.median(s["session_serialize_us"] for s in samples),
    }


def run_live_browser_bench(binary: str, runs: int) -> dict[str, float]:
    loaded_event = threading.Event()
    first_get_time: list[float] = []
    dom_load_time: list[float] = []

    html_body = (
        b"<!doctype html><html><head><title>Fjor Bench</title>"
        b"<style>body{background:#181a1f;color:#dce0e8;font-family:sans-serif;padding:24px}</style>"
        b"</head><body><h1>Fjor Benchmark Fixture</h1>"
        + b"<p>Lorem ipsum dolor sit amet, consectetur adipiscing elit.</p>" * 80
        + b"<script>window.addEventListener('load',()=>{fetch('/loaded');});</script>"
        + b"</body></html>"
    )

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            now = time.perf_counter()
            if self.path == "/":
                first_get_time.append(now)
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(html_body)))
                self.end_headers()
                self.wfile.write(html_body)
            elif self.path == "/loaded":
                dom_load_time.append(now)
                loaded_event.set()
                self.send_response(204)
                self.end_headers()
            else:
                self.send_response(404)
                self.end_headers()

        def log_message(self, *args):
            pass

    class ReusableTCPServer(socketserver.TCPServer):
        allow_reuse_address = True

    httpd = ReusableTCPServer(("127.0.0.1", 0), Handler)
    port = httpd.server_address[1]
    threading.Thread(target=httpd.serve_forever, daemon=True).start()

    window_ms_list: list[float] = []
    dom_load_ms_list: list[float] = []
    ui_rss_list: list[float] = []
    tree_rss_list: list[float] = []
    handoff_ms_list: list[float] = []

    try:
        for run_idx in range(runs):
            tmp = tempfile.mkdtemp(prefix=f"fjor-live-bench-{run_idx}-")
            try:
                env = make_isolated_env(tmp)
                loaded_event.clear()
                first_get_time.clear()
                dom_load_time.clear()

                t0 = time.perf_counter()
                proc = subprocess.Popen(
                    [binary, f"http://127.0.0.1:{port}/"],
                    env=env,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )

                window_ms = None
                deadline = t0 + 8.0
                while time.perf_counter() < deadline:
                    if window_ms is None and find_x11_window_for_pid(proc.pid):
                        window_ms = (time.perf_counter() - t0) * 1000.0
                    if loaded_event.is_set() and window_ms is not None:
                        break
                    time.sleep(0.01)

                if window_ms is not None:
                    window_ms_list.append(window_ms)
                if dom_load_time:
                    dom_load_ms_list.append((dom_load_time[0] - t0) * 1000.0)

                time.sleep(0.4)
                pids = descendant_pids(proc.pid)
                ui_rss_list.append(read_rss_mib(proc.pid))
                tree_rss_list.append(sum(read_rss_mib(p) for p in pids))

                # Measure single-instance handoff latency on the last run (5 iterations).
                if run_idx == runs - 1:
                    for _ in range(5):
                        th0 = time.perf_counter()
                        subprocess.run(
                            [binary, f"http://127.0.0.1:{port}/"],
                            env=env,
                            stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL,
                            check=True,
                        )
                        handoff_ms_list.append((time.perf_counter() - th0) * 1000.0)

                proc.terminate()
                try:
                    proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
            finally:
                shutil.rmtree(tmp, ignore_errors=True)
    finally:
        httpd.shutdown()

    def p95(values: list[float]) -> float:
        if not values:
            return 0.0
        ordered = sorted(values)
        idx = min(len(ordered) - 1, int(round(0.95 * (len(ordered) - 1))))
        return ordered[idx]

    return {
        "cold_window_median_ms": statistics.median(window_ms_list) if window_ms_list else 0.0,
        "cold_window_p95_ms": p95(window_ms_list),
        "cold_dom_load_median_ms": statistics.median(dom_load_ms_list) if dom_load_ms_list else 0.0,
        "ui_rss_median_mib": statistics.median(ui_rss_list) if ui_rss_list else 0.0,
        "total_tree_rss_median_mib": statistics.median(tree_rss_list) if tree_rss_list else 0.0,
        "handoff_median_ms": statistics.median(handoff_ms_list) if handoff_ms_list else 0.0,
    }


def main() -> None:
    runs = int(sys.argv[1]) if len(sys.argv) > 1 else 5
    binary = find_binary()
    micro = run_micro_bench(binary, runs)
    live = run_live_browser_bench(binary, runs) if os.environ.get("DISPLAY") else {}

    print(f"Binary: {binary} (median of {runs} runs)")
    print("| Mesure | Objectif | Mesuré | Statut |")
    print("|---|---|---|---|")
    if live:
        w = live["cold_window_median_ms"]
        d = live["cold_dom_load_median_ms"]
        ui_mem = live["ui_rss_median_mib"]
        tot_mem = live["total_tree_rss_median_mib"]
        h = live["handoff_median_ms"]
        print(f"| Lancement à froid → fenêtre X11 | < 350 ms | {w:.1f} ms (p95 {live['cold_window_p95_ms']:.1f} ms) | {'✅' if w < 350 else '⚠️'} |")
        print(f"| Lancement à froid → page DOM `load` | < 800 ms | {d:.1f} ms | {'✅' if d < 800 else '⚠️'} |")
        print(f"| Mémoire UI (`fjor` VmRSS) | < 180 Mo | {ui_mem:.1f} Mo | {'✅' if ui_mem < 180 else '❌'} |")
        print(f"| Mémoire totale (UI + WebKit) | info | {tot_mem:.1f} Mo | ℹ️ |")
        print(f"| Instance unique (passage d'URL) | < 20 ms | {h:.1f} ms | {'✅' if h < 20 else '⚠️'} |")

    ad = micro["adblock_50k_lookup_us"]
    hi = micro["history_10k_search_ms"]
    ba = micro["bang_resolve_us"]
    cf = micro["config_preset_parse_us"]
    se = micro["session_serialize_us"]
    print(f"| Bloqueur (50 000 règles) | < 500 µs | {ad:.2f} µs | {'✅' if ad < 500 else '❌'} |")
    print(f"| Recherche historique (10 000 entrées) | < 20 ms | {hi:.2f} ms | {'✅' if hi < 20 else '❌'} |")
    print(f"| Résolution bang | < 50 µs | {ba:.2f} µs | {'✅' if ba < 50 else '❌'} |")
    print(f"| Config + preset TOML | < 1000 µs | {cf:.2f} µs | {'✅' if cf < 1000 else '❌'} |")
    print(f"| Sérialisation session (20 onglets) | < 500 µs | {se:.2f} µs | {'✅' if se < 500 else '❌'} |")

    combined = {**micro, **live}
    print("BENCH_JSON:" + json.dumps(combined))

    if ad >= 500 or hi >= 20:
        sys.exit(1)


if __name__ == "__main__":
    main()
