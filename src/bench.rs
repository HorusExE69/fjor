//! Reproducible micro-benchmarks invoked by `fjor --bench` and `tools/bench.py`.
//!
//! Verifies core performance targets from `docs/DESIGN.md` (ad-block lookup across
//! 50 000 rules, 10 000-entry history search, bang resolution, config/preset merge,
//! and session serialization) and prints a machine-readable JSON line alongside a
//! French summary.

use std::time::Instant;

use serde::Serialize;

use crate::adblock::Blocker;
use crate::bangs::{SearchConfig, resolve_input};
use crate::config::parse_config_with_preset;
use crate::history::HistoryStore;
use crate::session::{BrowserSession, SessionTab, SplitNode};

/// Structured benchmark output consumed by `tools/bench.py`.
#[derive(Debug, Serialize)]
pub struct BenchReport {
    pub adblock_50k_lookup_us: f64,
    pub history_10k_search_ms: f64,
    pub bang_resolve_us: f64,
    pub config_preset_parse_us: f64,
    pub session_serialize_us: f64,
}

/// Runs the built-in benchmark suite and prints both human-readable French output and JSON.
pub fn run_bench() {
    // 1. Ad-blocker: 50,000 domain rules lookup
    let mut blocker = Blocker::empty(true);
    let mut rules = String::with_capacity(50_000 * 24);
    for index in 0..50_000 {
        rules.push_str(&format!("||tracker-{index}.ads.invalid^\n"));
    }
    blocker.load_rules_str(&rules);
    let start = Instant::now();
    let mut hits = 0usize;
    for index in 0..2000 {
        let url = format!("https://sub.tracker-{index}.ads.invalid/pixel.js");
        if blocker.should_block(&url, Some("https://example.org")) {
            hits += 1;
        }
    }
    let adblock_50k_lookup_us = start.elapsed().as_secs_f64() * 1_000_000.0 / 2000.0;
    assert_eq!(hits, 2000);

    // 2. History search across 10,000 entries
    let mut history = HistoryStore::in_memory();
    for index in 0..10_000 {
        history.record_visit(
            &format!("https://docs.example.org/item/{index}"),
            &format!("Article technique {index}"),
        );
    }
    history.record_visit("https://book.servo.org/embedding", "Servo Embedding Guide");
    let start = Instant::now();
    let results = history.search("servo embedding", 20);
    let history_10k_search_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(results.len(), 1);

    // 3. Bang resolution
    let search = SearchConfig::default();
    let start = Instant::now();
    for _ in 0..1000 {
        let _ = resolve_input("!gh servo gpui", &search);
    }
    let bang_resolve_us = start.elapsed().as_secs_f64() * 1_000_000.0 / 1000.0;

    // 4. Config + preset merge
    let start = Instant::now();
    for _ in 0..200 {
        let _ = parse_config_with_preset(
            crate::config::DEFAULT_SETTINGS_TOML,
            Some(("presets/sidebar.toml", "[ui]\nlayout = \"sidebar\"\n")),
        );
    }
    let config_preset_parse_us = start.elapsed().as_secs_f64() * 1_000_000.0 / 200.0;

    // 5. Session serialization
    let session = BrowserSession {
        root: SplitNode::Tabs {
            tabs: (0..20)
                .map(|idx| SessionTab {
                    url: format!("https://example.org/{idx}"),
                    title: format!("Onglet {idx}"),
                })
                .collect(),
            active_index: 0,
        },
        active_pane: 0,
        sidebar_open: false,
        window_width: 1920.0,
        window_height: 1080.0,
    };
    let start = Instant::now();
    for _ in 0..500 {
        let _ = serde_json::to_string_pretty(&session);
    }
    let session_serialize_us = start.elapsed().as_secs_f64() * 1_000_000.0 / 500.0;

    let report = BenchReport {
        adblock_50k_lookup_us,
        history_10k_search_ms,
        bang_resolve_us,
        config_preset_parse_us,
        session_serialize_us,
    };

    println!("=== Mesures Fjor (--bench) ===");
    println!(
        "Bloqueur (50 000 règles) : {:.2} µs/requête (objectif < 500 µs)",
        report.adblock_50k_lookup_us
    );
    println!(
        "Recherche historique (10 000 entrées) : {:.2} ms (objectif < 20 ms)",
        report.history_10k_search_ms
    );
    println!("Résolution bang : {:.2} µs", report.bang_resolve_us);
    println!(
        "Chargement config + preset : {:.2} µs",
        report.config_preset_parse_us
    );
    println!(
        "Sérialisation session (20 onglets) : {:.2} µs",
        report.session_serialize_us
    );
    if let Ok(json) = serde_json::to_string(&report) {
        println!("JSON:{json}");
    }
}
