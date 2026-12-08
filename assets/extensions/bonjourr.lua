-- Bonjourr startpage extension for Fjor (default new tab)
fjor.register_extension({
  id = "bonjourr",
  name = "Bonjourr",
  description = "Configurable minimalist startpage (clock, weather, search, links, notes, quotes, pomodoro, custom CSS)",
  version = "2.0",
})

local t = fjor.theme
local is_translucent = (fjor.backdrop.mode ~= "opaque")
local page_bg = is_translucent and "transparent" or t.background
local card_bg = is_translucent and "rgba(255, 255, 255, 0.08)" or t.muted
local default_lang = fjor.language or "fr"

local raw_saved = fjor.storage.read_json("bonjourr") or "{}"
-- Prevent user Custom CSS / Notes containing </script> from breaking out of the inline script tag.
local safe_saved_json = raw_saved:gsub("</", "<\\/")

local template = [==[<!doctype html>
<html>
<head>
<meta charset="utf-8">
<title>Bonjourr</title>
<style>
  :root {
    color-scheme: __COLOR_SCHEME__;
    --theme-bg: __PAGE_BG__;
    --theme-fg: __FG__;
    --theme-muted: __CARD_BG__;
    --theme-border: __BORDER__;
    --theme-accent: __ACCENT__;
    --theme-sub: __SUB__;
    --bg: var(--theme-bg);
    --fg: var(--theme-fg);
    --surface: var(--theme-muted);
    --surface-hover: rgba(255, 255, 255, 0.14);
    --border: rgba(255, 255, 255, 0.14);
    --accent: var(--theme-accent);
    --sub: var(--theme-sub);
    --font-stack: -apple-system, BlinkMacSystemFont, "SF Pro Display", Inter, "Segoe UI", system-ui, sans-serif;
    --font-weight: 500;
    --ui-scale: 1;
    --grid-gap: 20px;
    --clock-scale: 1;
    --greeting-scale: 1;
    --search-width: 560px;
    --search-alpha: 0.16;
    --links-cols: 4;
    --notes-width: 440px;
    --notes-alpha: 0.16;
    --bg-blur: 0px;
    --bg-brightness: 100%;
    --shadow: 0 10px 34px rgba(0, 0, 0, 0.24);
  }
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    width: 100%;
    height: 100%;
    background: var(--bg) !important;
    color: var(--fg);
    font-family: var(--font-stack);
    font-weight: var(--font-weight);
    overflow-x: hidden;
    overflow-y: auto;
    -webkit-font-smoothing: antialiased;
  }
  body.theme-light {
    --surface-hover: rgba(0, 0, 0, 0.08);
    --border: rgba(0, 0, 0, 0.12);
    --shadow: 0 10px 30px rgba(0, 0, 0, 0.12);
  }
  body.theme-light:not(.custom-bg) {
    --fg: #1b1720;
    --sub: #575061;
    --surface: rgba(255, 255, 255, 0.72);
  }
  body.theme-dark:not(.custom-bg) {
    --fg: #f3eff8;
    --sub: #a9a1b5;
    --surface: rgba(28, 24, 34, 0.56);
  }
  body.custom-bg {
    --fg: #f6f4fa;
    --sub: rgba(246, 244, 250, 0.74);
    --surface: rgba(20, 18, 26, 0.34);
    --border: rgba(255, 255, 255, 0.18);
  }
  body.theme-light.custom-bg.light-surface {
    --fg: #1b1720;
    --sub: rgba(27, 23, 32, 0.72);
    --surface: rgba(255, 255, 255, 0.45);
    --border: rgba(0, 0, 0, 0.12);
  }

  #bg-layer {
    position: fixed;
    inset: -24px;
    z-index: 0;
    background-size: cover;
    background-position: center;
    background-repeat: no-repeat;
    filter: blur(var(--bg-blur)) brightness(var(--bg-brightness));
    transition: opacity 220ms ease, filter 180ms ease;
    pointer-events: none;
  }
  #bg-scrim {
    position: fixed;
    inset: 0;
    z-index: 0;
    background: radial-gradient(circle at 50% 35%, rgba(0, 0, 0, 0.06), rgba(0, 0, 0, 0.38));
    opacity: 0;
    pointer-events: none;
    transition: opacity 200ms ease;
  }
  body.has-dim #bg-scrim {
    opacity: 1;
  }

  .app-shell {
    position: relative;
    z-index: 1;
    min-height: 100%;
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 36px 28px 64px;
  }

  .stage {
    width: min(1060px, 94vw);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--grid-gap);
    transform: scale(var(--ui-scale));
    transform-origin: center center;
  }
  .stage.cols-2,
  .stage.cols-3 {
    display: grid;
    align-items: start;
    justify-items: center;
  }
  .stage.cols-2 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .stage.cols-3 {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .stage.cols-2 .span-all,
  .stage.cols-3 .span-all {
    grid-column: 1 / -1;
  }
  @media (max-width: 820px) {
    .stage.cols-2, .stage.cols-3 {
      display: flex;
    }
  }

  .hidden { display: none !important; }

  .widget-hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    text-align: center;
    width: 100%;
  }

  .clock-digital {
    font-size: calc(clamp(3.2rem, 7.6vw, 5.4rem) * var(--clock-scale));
    font-weight: 600;
    letter-spacing: -0.04em;
    line-height: 1;
    color: var(--fg);
    font-variant-numeric: tabular-nums;
    text-shadow: 0 2px 18px rgba(0, 0, 0, 0.16);
  }
  .clock-ampm {
    font-size: 0.34em;
    font-weight: 500;
    letter-spacing: 0.04em;
    margin-left: 8px;
    opacity: 0.78;
    vertical-align: super;
  }

  .clock-analog {
    width: calc(148px * var(--clock-scale));
    height: calc(148px * var(--clock-scale));
    filter: drop-shadow(0 6px 20px rgba(0, 0, 0, 0.18));
  }
  .clock-analog .dial {
    fill: var(--surface);
    stroke: var(--border);
    stroke-width: 2;
  }
  .clock-analog .tick {
    stroke: var(--sub);
    stroke-linecap: round;
  }
  .clock-analog .dial-num {
    fill: var(--fg);
    font-size: 9px;
    font-weight: 600;
    text-anchor: middle;
    dominant-baseline: central;
  }
  .clock-analog .hand-hour {
    stroke: var(--fg);
    stroke-width: 3.4;
    stroke-linecap: round;
  }
  .clock-analog .hand-min {
    stroke: var(--fg);
    stroke-width: 2.3;
    stroke-linecap: round;
  }
  .clock-analog .hand-sec {
    stroke: var(--accent);
    stroke-width: 1.4;
    stroke-linecap: round;
  }
  .clock-analog .center-dot {
    fill: var(--accent);
  }

  .date-line {
    font-size: 0.96rem;
    color: var(--sub);
    letter-spacing: 0.01em;
  }

  .world-clocks {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    margin-top: 2px;
  }
  .world-pill {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 5px 12px;
    border-radius: 999px;
    background: var(--surface);
    border: 1px solid var(--border);
    backdrop-filter: blur(16px);
    -webkit-backdrop-filter: blur(16px);
    font-size: 0.78rem;
  }
  .world-pill .wc-zone { color: var(--sub); }
  .world-pill .wc-time { font-variant-numeric: tabular-nums; font-weight: 600; }

  .greeting-weather {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    text-align: center;
  }
  .greeting-text {
    font-size: calc(1.35rem * var(--greeting-scale));
    font-weight: 500;
    color: var(--fg);
  }
  .weather-chip {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 6px 14px;
    border-radius: 999px;
    background: var(--surface);
    border: 1px solid var(--border);
    backdrop-filter: blur(16px);
    -webkit-backdrop-filter: blur(16px);
    font-size: 0.86rem;
    color: var(--fg);
  }
  .weather-chip .w-sub { color: var(--sub); font-size: 0.8rem; }

  .search-wrap {
    width: min(var(--search-width), 90vw);
  }
  .search-form {
    position: relative;
    display: flex;
    align-items: center;
    width: 100%;
    border-radius: 14px;
    border: 1px solid var(--border);
    background: rgba(255, 255, 255, var(--search-alpha));
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    box-shadow: var(--shadow);
    transition: border-color 140ms ease, box-shadow 140ms ease, background 140ms ease;
  }
  body.theme-dark .search-form {
    background: rgba(24, 21, 30, calc(var(--search-alpha) + 0.25));
  }
  body.theme-light:not(.custom-bg) .search-form {
    background: rgba(255, 255, 255, calc(var(--search-alpha) + 0.55));
  }
  .search-form:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 30%, transparent), var(--shadow);
  }
  .search-icon {
    margin-left: 15px;
    color: var(--sub);
    flex-shrink: 0;
    display: flex;
  }
  .search-input {
    width: 100%;
    padding: 13px 16px 13px 10px;
    border: 0;
    background: transparent;
    color: var(--fg);
    font: inherit;
    font-size: 0.96rem;
    outline: none;
  }
  .search-input::placeholder { color: var(--sub); }

  .links-section {
    width: min(760px, 92vw);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }
  .links-grid {
    display: grid;
    grid-template-columns: repeat(var(--links-cols), minmax(72px, 108px));
    justify-content: center;
    gap: 12px;
    width: 100%;
    justify-items: center;
  }
  .links-grid.style-text {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
  }
  .link-tile {
    width: 100%;
    max-width: 112px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 7px;
    padding: 10px 8px;
    border-radius: 14px;
    text-decoration: none;
    color: var(--fg);
    cursor: pointer;
    background: transparent;
    border: 1px solid transparent;
    transition: transform 130ms ease, background 130ms ease, border-color 130ms ease;
  }
  .link-tile:hover {
    transform: translateY(-2px);
    background: var(--surface);
    border-color: var(--border);
  }
  .links-grid.style-compact .link-tile {
    max-width: 90px;
    padding: 8px 6px;
  }
  .links-grid.style-text .link-tile {
    width: auto;
    max-width: none;
    flex-direction: row;
    padding: 6px 13px;
    border-radius: 999px;
    background: var(--surface);
    border-color: var(--border);
    backdrop-filter: blur(14px);
    -webkit-backdrop-filter: blur(14px);
  }
  .link-icon-box {
    width: 52px;
    height: 52px;
    border-radius: 14px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--surface);
    border: 1px solid var(--border);
    backdrop-filter: blur(18px);
    -webkit-backdrop-filter: blur(18px);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.16);
    overflow: hidden;
    position: relative;
  }
  .links-grid.style-medium .link-icon-box { width: 44px; height: 44px; border-radius: 12px; }
  .links-grid.style-compact .link-icon-box { width: 34px; height: 34px; border-radius: 10px; }
  .links-grid.style-text .link-icon-box { display: none; }
  .link-icon-img {
    width: 54%;
    height: 54%;
    object-fit: contain;
    border-radius: 4px;
  }
  body.theme-dark .link-icon-img {
    filter: drop-shadow(0 0 1.2px rgba(255, 255, 255, 0.55));
  }
  .link-monogram {
    font-size: 1.15rem;
    font-weight: 600;
    color: var(--fg);
    line-height: 1;
  }
  .links-grid.style-compact .link-monogram { font-size: 0.9rem; }
  .link-label {
    font-size: 0.78rem;
    color: var(--fg);
    text-align: center;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .link-tile.no-title .link-label { display: none; }
  .link-add-tile {
    border-style: dashed;
    border-color: var(--border);
    opacity: 0.78;
  }
  .link-add-tile:hover { opacity: 1; border-color: var(--accent); }

  .quick-add-pop {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--surface);
    border: 1px solid var(--border);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    box-shadow: var(--shadow);
  }
  .quick-add-pop input {
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: rgba(0, 0, 0, 0.16);
    color: var(--fg);
    font: inherit;
    font-size: 0.82rem;
    outline: none;
  }

  .card-widget {
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--border);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    box-shadow: var(--shadow);
    padding: 14px 16px;
    width: 100%;
  }

  .notes-card {
    width: min(var(--notes-width), 92vw);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  body.theme-dark .notes-card {
    background: rgba(24, 21, 30, calc(var(--notes-alpha) + 0.28));
  }
  body.theme-light:not(.custom-bg) .notes-card {
    background: rgba(255, 255, 255, calc(var(--notes-alpha) + 0.56));
  }
  .notes-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 0.78rem;
    color: var(--sub);
  }
  .notes-textarea {
    width: 100%;
    min-height: 92px;
    resize: vertical;
    border: 0;
    background: transparent;
    color: var(--fg);
    font: inherit;
    font-size: 0.88rem;
    line-height: 1.5;
    outline: none;
  }
  .notes-textarea.align-center { text-align: center; }
  .notes-textarea.align-right { text-align: right; }
  .notes-checklist {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 0.88rem;
  }
  .note-check-row {
    display: flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    padding: 2px 0;
  }
  .note-check-row.done span {
    text-decoration: line-through;
    opacity: 0.6;
  }

  .pomodoro-card {
    max-width: 340px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }
  .pomo-modes {
    display: flex;
    gap: 6px;
  }
  .pomo-time {
    font-size: 2.1rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.02em;
  }
  .pomo-actions {
    display: flex;
    gap: 8px;
  }

  .quotes-box {
    max-width: min(640px, 90vw);
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 4px 12px;
  }
  .quote-text {
    font-size: 0.94rem;
    line-height: 1.5;
    color: var(--fg);
    opacity: 0.92;
  }
  .quote-author {
    font-size: 0.8rem;
    color: var(--sub);
    opacity: 0;
    transition: opacity 150ms ease;
  }
  .quotes-box.always-author .quote-author,
  .quotes-box:hover .quote-author {
    opacity: 1;
  }

  /* Pill / button primitives */
  .btn {
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--fg);
    border-radius: 8px;
    padding: 6px 11px;
    font: inherit;
    font-size: 0.78rem;
    cursor: pointer;
    transition: border-color 120ms ease, background 120ms ease;
  }
  .btn:hover { border-color: var(--accent); background: var(--surface-hover); }
  .btn.active {
    background: var(--accent);
    color: #16131a;
    border-color: var(--accent);
    font-weight: 600;
  }
  .btn.danger {
    border-color: rgba(232, 114, 140, 0.55);
    color: #f38ba8;
  }

  /* Settings launcher */
  #settings-fab {
    position: fixed;
    right: 18px;
    bottom: 18px;
    z-index: 30;
    width: 38px;
    height: 38px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--fg);
    backdrop-filter: blur(18px);
    -webkit-backdrop-filter: blur(18px);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    box-shadow: var(--shadow);
    transition: opacity 160ms ease, transform 160ms ease, border-color 120ms ease;
  }
  #settings-fab:hover {
    border-color: var(--accent);
    transform: rotate(22deg);
  }
  body.hide-fab #settings-fab {
    opacity: 0.08;
  }
  body.hide-fab #settings-fab:hover {
    opacity: 1;
  }

  /* Slide-out Settings Drawer */
  #drawer-backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
    background: rgba(8, 7, 12, 0.34);
    opacity: 0;
    pointer-events: none;
    transition: opacity 180ms ease;
  }
  #drawer-backdrop.open {
    opacity: 1;
    pointer-events: auto;
  }
  #settings-drawer {
    position: fixed;
    top: 12px;
    right: 12px;
    bottom: 12px;
    width: min(410px, calc(100vw - 24px));
    z-index: 50;
    border-radius: 18px;
    border: 1px solid var(--border);
    background: rgba(25, 22, 32, 0.88);
    color: #f2eef8;
    backdrop-filter: blur(28px);
    -webkit-backdrop-filter: blur(28px);
    box-shadow: 0 22px 54px rgba(0, 0, 0, 0.45);
    display: flex;
    flex-direction: column;
    transform: translateX(calc(100% + 28px));
    transition: transform 200ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  body.theme-light #settings-drawer {
    background: rgba(248, 247, 252, 0.92);
    color: #1d1924;
    --border: rgba(0, 0, 0, 0.12);
    --surface: rgba(0, 0, 0, 0.05);
    --surface-hover: rgba(0, 0, 0, 0.09);
    --sub: #5c5468;
  }
  #settings-drawer.open {
    transform: translateX(0);
  }
  .drawer-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border);
  }
  .drawer-title {
    font-size: 0.96rem;
    font-weight: 600;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .drawer-body {
    flex: 1;
    overflow-y: auto;
    padding: 14px 16px 24px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .sec-card {
    border: 1px solid var(--border);
    background: rgba(255, 255, 255, 0.04);
    border-radius: 12px;
    padding: 12px 13px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  body.theme-light .sec-card {
    background: rgba(255, 255, 255, 0.7);
  }
  .sec-title {
    font-size: 0.78rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--accent);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .field-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    font-size: 0.82rem;
  }
  .field-col {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 0.82rem;
  }
  .pill-group {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .ctrl-input,
  .ctrl-select,
  .ctrl-textarea {
    width: 100%;
    padding: 7px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: rgba(0, 0, 0, 0.18);
    color: inherit;
    font: inherit;
    font-size: 0.8rem;
    outline: none;
  }
  body.theme-light .ctrl-input,
  body.theme-light .ctrl-select,
  body.theme-light .ctrl-textarea {
    background: rgba(0, 0, 0, 0.04);
  }
  .ctrl-input:focus,
  .ctrl-select:focus,
  .ctrl-textarea:focus {
    border-color: var(--accent);
  }
  .ctrl-textarea {
    min-height: 78px;
    resize: vertical;
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 0.76rem;
    line-height: 1.45;
  }
  .ctrl-range {
    width: 132px;
    accent-color: var(--accent);
  }
  .grad-grid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 6px;
  }
  .grad-swatch {
    height: 28px;
    border-radius: 7px;
    border: 2px solid transparent;
    cursor: pointer;
  }
  .grad-swatch.active {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px #fff;
  }
  .switch {
    position: relative;
    width: 36px;
    height: 20px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: rgba(120, 114, 134, 0.35);
    cursor: pointer;
    flex-shrink: 0;
    transition: background 140ms ease;
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 999px;
    background: #fff;
    transition: transform 140ms ease;
  }
  .switch.on {
    background: var(--accent);
    border-color: var(--accent);
  }
  .switch.on::after {
    transform: translateX(16px);
    background: #18141e;
  }
  .link-mgr-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 5px 8px;
    border-radius: 8px;
    border: 1px solid var(--border);
    font-size: 0.78rem;
  }
  .link-mgr-meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex: 1;
  }
  .status-msg {
    font-size: 0.76rem;
    color: var(--accent);
  }
</style>
<style id="bonjourr-custom-css"></style>
</head>
<body>
  <div id="bg-layer"></div>
  <div id="bg-scrim"></div>

  <div class="app-shell">
    <main id="stage" class="stage">
      <section id="hero-section" class="widget-hero span-all">
        <div id="digital-clock" class="clock-digital"></div>
        <svg id="analog-clock" class="clock-analog hidden" viewBox="0 0 120 120" aria-label="Analog clock">
          <circle class="dial" cx="60" cy="60" r="56"></circle>
          <g id="analog-marks"></g>
          <line id="hand-hour" class="hand-hour" x1="60" y1="60" x2="60" y2="31"></line>
          <line id="hand-min" class="hand-min" x1="60" y1="60" x2="60" y2="19"></line>
          <line id="hand-sec" class="hand-sec" x1="60" y1="66" x2="60" y2="16"></line>
          <circle class="center-dot" cx="60" cy="60" r="3.2"></circle>
        </svg>
        <div id="date-line" class="date-line"></div>
        <div id="world-clocks" class="world-clocks hidden"></div>
      </section>

      <section id="greeting-weather-section" class="greeting-weather span-all">
        <div id="greeting-text" class="greeting-text"></div>
        <div id="weather-chip" class="weather-chip hidden"></div>
      </section>

      <section id="search-section" class="search-wrap span-all">
        <form id="search-form" class="search-form">
          <span class="search-icon" aria-hidden="true">
            <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>
          </span>
          <input id="bonjourr-search" class="search-input" type="text" autocomplete="off" autofocus />
        </form>
      </section>

      <section id="links-section" class="links-section span-all">
        <div id="links-grid" class="links-grid"></div>
        <form id="quick-add-pop" class="quick-add-pop hidden">
          <input id="qa-title" type="text" placeholder="Title" style="width:120px" />
          <input id="qa-url" type="text" placeholder="https://..." style="width:200px" />
          <input id="qa-icon" type="text" placeholder="Icon" style="width:68px" />
          <button type="submit" class="btn active" id="qa-save-btn">Add</button>
          <button type="button" class="btn" id="qa-cancel-btn">Cancel</button>
        </form>
      </section>

      <section id="notes-section" class="card-widget notes-card hidden">
        <div class="notes-header">
          <span id="notes-title-lbl">Notes</span>
          <button type="button" class="btn" id="notes-mode-btn"></button>
        </div>
        <textarea id="notes-textarea" class="notes-textarea"></textarea>
        <div id="notes-checklist" class="notes-checklist hidden"></div>
      </section>

      <section id="pomodoro-section" class="card-widget pomodoro-card hidden">
        <div class="pomo-modes">
          <button type="button" class="btn" data-pomo-mode="focus" id="pomo-mode-focus"></button>
          <button type="button" class="btn" data-pomo-mode="short" id="pomo-mode-short"></button>
          <button type="button" class="btn" data-pomo-mode="long" id="pomo-mode-long"></button>
        </div>
        <div id="pomo-display" class="pomo-time">25:00</div>
        <div class="pomo-actions">
          <button type="button" class="btn active" id="pomo-toggle-btn"></button>
          <button type="button" class="btn" id="pomo-reset-btn"></button>
        </div>
      </section>

      <section id="quotes-section" class="quotes-box span-all hidden">
        <div id="quote-text" class="quote-text"></div>
        <div id="quote-author" class="quote-author"></div>
      </section>
    </main>
  </div>

  <button id="settings-fab" type="button" title="Bonjourr">
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>
  </button>

  <div id="drawer-backdrop"></div>
  <aside id="settings-drawer" aria-hidden="true">
    <div class="drawer-head">
      <div class="drawer-title" id="drawer-title">Bonjourr</div>
      <button type="button" class="btn" id="drawer-close">✕</button>
    </div>
    <div class="drawer-body" id="drawer-body"></div>
  </aside>

  <script>
    (function() {
      const FJOR_LANG = "__DEFAULT_LANG__";
      const FJOR_DARK = __FJOR_DARK__;
      const SAVED_DATA = __SAVED_JSON__;

      const GRADIENTS = [
        { id: "aurora", name: "Aurora", css: "linear-gradient(135deg, #1b1720 0%, #2a3a3d 48%, #496e62 100%)", light: false },
        { id: "verdant", name: "Verdant Dusk", css: "linear-gradient(145deg, #17141d 0%, #282138 50%, #3d5b54 100%)", light: false },
        { id: "alpine", name: "Alpine Dawn", css: "linear-gradient(145deg, #d7e5ec 0%, #f1ded8 52%, #dce5f2 100%)", light: true },
        { id: "ocean", name: "Midnight Ocean", css: "linear-gradient(135deg, #0b132b 0%, #1c2541 55%, #3a506b 100%)", light: false },
        { id: "kyoto", name: "Kyoto Peach", css: "linear-gradient(135deg, #2b1e2f 0%, #7d4459 55%, #d68c7a 100%)", light: false },
        { id: "slate", name: "Carbon Slate", css: "linear-gradient(140deg, #111317 0%, #20252d 55%, #2f3844 100%)", light: false },
        { id: "nordic", name: "Nordic Mist", css: "linear-gradient(140deg, #cfd9df 0%, #e2ebf0 100%)", light: true },
        { id: "solar", name: "Solar Flare", css: "linear-gradient(135deg, #1d1527 0%, #5c2a4b 55%, #cc6b49 100%)", light: false }
      ];

      const QUOTES_BY_CAT = {
        classic: [
          ["Simplicity is the ultimate sophistication.", "Leonardo da Vinci"],
          ["Perfection is achieved not when there is nothing more to add, but when there is nothing left to take away.", "Antoine de Saint-Exupery"],
          ["Make it simple, but significant.", "Don Draper"],
          ["Well begun is half done.", "Aristotle"]
        ],
        stoic: [
          ["Waste no more time arguing about what a good person should be. Be one.", "Marcus Aurelius"],
          ["We suffer more often in imagination than in reality.", "Seneca"],
          ["He who has a why to live can bear almost any how.", "Friedrich Nietzsche"],
          ["How we spend our days is, of course, how we spend our lives.", "Annie Dillard"]
        ],
        craft: [
          ["Less, but better.", "Dieter Rams"],
          ["Details are not the details. They make the design.", "Charles Eames"],
          ["Small sharp tools do one thing well.", "Unix philosophy"],
          ["Clarity is the counterbalance of profound thoughts.", "Luc de Clapiers"]
        ]
      };

      const SEARCH_ENGINES = {
        fjor: { label: "Fjor", tpl: null },
        duckduckgo: { label: "DuckDuckGo", tpl: "https://duckduckgo.com/?q={}" },
        google: { label: "Google", tpl: "https://www.google.com/search?q={}" },
        startpage: { label: "Startpage", tpl: "https://www.startpage.com/sp/search?query={}" },
        brave: { label: "Brave", tpl: "https://search.brave.com/search?q={}" },
        ecosia: { label: "Ecosia", tpl: "https://www.ecosia.org/search?q={}" },
        qwant: { label: "Qwant", tpl: "https://www.qwant.com/?q={}" },
        kagi: { label: "Kagi", tpl: "https://kagi.com/search?q={}" },
        custom: { label: "Custom", tpl: "https://duckduckgo.com/?q={}" }
      };

      const FONTS = {
        system: '-apple-system, BlinkMacSystemFont, "SF Pro Display", Inter, system-ui, sans-serif',
        serif: 'Georgia, "Iowan Old Style", "Palatino Linotype", serif',
        mono: '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace',
        geometric: '"Plus Jakarta Sans", Futura, "Avenir Next", system-ui, sans-serif',
        rounded: '"SF Pro Rounded", ui-rounded, "Nunito", system-ui, sans-serif'
      };

      const I18N = {
        fr: {
          title: "Bonjourr",
          settings: "Réglages Bonjourr",
          close: "Fermer",
          morning: "Bonjour",
          evening: "Bonsoir",
          searchPlaceholder: "Rechercher sur le web ou saisir une adresse…",
          secGeneral: "Général",
          secBackground: "Arrière-plan",
          secTime: "Heure & Date",
          secGreeting: "Accueil & Météo",
          secSearch: "Barre de recherche",
          secLinks: "Liens rapides",
          secQuotes: "Citations",
          secNotes: "Notes",
          secPomodoro: "Pomodoro",
          secCss: "CSS personnalisé & Sauvegarde",
          lang: "Langue",
          dark: "Apparence",
          tabTitle: "Titre de l’onglet",
          font: "Police",
          weight: "Graisse",
          scale: "Échelle",
          gap: "Espacement",
          layout: "Colonnes",
          hideBtn: "Masquer le bouton réglages",
          bgType: "Type",
          bgTheme: "Thème Fjor",
          bgColor: "Couleur",
          bgGradient: "Dégradé",
          bgUrl: "Image URL",
          blur: "Flou",
          brightness: "Luminosité",
          dim: "Voile sombre",
          show: "Afficher",
          clockStyle: "Style",
          digital: "Numérique",
          analog: "Analogique",
          analogFace: "Cadran",
          ampm: "Format 12h",
          seconds: "Secondes",
          clockSize: "Taille horloge",
          showDate: "Date",
          dateFormat: "Format date",
          worldClocks: "Horloges mondiales",
          addZone: "Ajouter fuseau",
          name: "Prénom",
          greetingSize: "Taille accueil",
          weather: "Météo (Open-Meteo)",
          city: "Ville",
          fetchWeather: "Actualiser",
          unit: "Unité",
          detail: "Détail",
          engine: "Moteur",
          customTpl: "URL ({})",
          placeholder: "Texte indicatif",
          newTab: "Ouvrir dans un nouvel onglet",
          width: "Largeur",
          opacity: "Opacité",
          linkStyle: "Style icônes",
          cols: "Colonnes",
          showTitles: "Libellés",
          showAdd: "Bouton + sur la page",
          addLink: "Ajouter un lien",
          category: "Catégorie",
          alwaysAuthor: "Toujours afficher l’auteur",
          customQuotes: "Citations persos (Citation — Auteur)",
          nextQuote: "Nouvelle citation",
          notes: "Notes",
          notesPh: "- [ ] Tâche à faire\nNotes rapides…",
          checklist: "Checklist",
          editMode: "Éditer",
          align: "Alignement",
          pomoFocus: "Focus",
          pomoShort: "Pause courte",
          pomoLong: "Pause longue",
          start: "Démarrer",
          pause: "Pause",
          reset: "Réinitialiser",
          customCss: "CSS personnalisé",
          exportJson: "Exporter JSON",
          importJson: "Importer JSON",
          apply: "Appliquer",
          copy: "Copier",
          copied: "Copié",
          resetAll: "Réinitialiser Bonjourr",
          confirmReset: "Confirmer la réinitialisation ?",
          weatherOffline: "Météo indisponible",
          saved: "Enregistré"
        },
        en: {
          title: "Bonjourr",
          settings: "Bonjourr Settings",
          close: "Close",
          morning: "Good morning",
          afternoon: "Good afternoon",
          evening: "Good evening",
          searchPlaceholder: "Search the web or enter an address…",
          secGeneral: "General",
          secBackground: "Background",
          secTime: "Time & Date",
          secGreeting: "Greeting & Weather",
          secSearch: "Search Bar",
          secLinks: "Quick Links",
          secQuotes: "Quotes",
          secNotes: "Notes",
          secPomodoro: "Pomodoro",
          secCss: "Custom CSS & Backup",
          lang: "Language",
          dark: "Appearance",
          tabTitle: "Tab title",
          font: "Font",
          weight: "Weight",
          scale: "UI scale",
          gap: "Grid spacing",
          layout: "Columns",
          hideBtn: "Hide settings button",
          bgType: "Type",
          bgTheme: "Fjor Theme",
          bgColor: "Solid Color",
          bgGradient: "Gradient",
          bgUrl: "Image URL",
          blur: "Blur",
          brightness: "Brightness",
          dim: "Dark vignette",
          show: "Enabled",
          clockStyle: "Style",
          digital: "Digital",
          analog: "Analog",
          analogFace: "Clock face",
          ampm: "12-hour AM/PM",
          seconds: "Seconds",
          clockSize: "Clock size",
          showDate: "Show date",
          dateFormat: "Date format",
          worldClocks: "World clocks",
          addZone: "Add timezone",
          name: "Your name",
          greetingSize: "Greeting size",
          weather: "Weather (Open-Meteo)",
          city: "City",
          fetchWeather: "Refresh",
          unit: "Unit",
          detail: "Detail",
          engine: "Search engine",
          customTpl: "Template ({})",
          placeholder: "Placeholder",
          newTab: "Open in new tab",
          width: "Width",
          opacity: "Opacity",
          linkStyle: "Icon style",
          cols: "Columns",
          showTitles: "Show titles",
          showAdd: "Show + button",
          addLink: "Add link",
          category: "Category",
          alwaysAuthor: "Always show author",
          customQuotes: "Custom quotes (Quote — Author)",
          nextQuote: "Next quote",
          notes: "Notes",
          notesPh: "- [ ] Checklist task\nQuick note…",
          checklist: "Checklist",
          editMode: "Edit",
          align: "Align",
          pomoFocus: "Focus",
          pomoShort: "Short break",
          pomoLong: "Long break",
          start: "Start",
          pause: "Pause",
          reset: "Reset",
          customCss: "Custom CSS",
          exportJson: "Export JSON",
          importJson: "Import JSON",
          apply: "Apply",
          copy: "Copy",
          copied: "Copied",
          resetAll: "Reset Bonjourr",
          confirmReset: "Click again to confirm reset",
          weatherOffline: "Weather unavailable",
          saved: "Saved"
        },
        es: {
          title: "Bonjourr",
          settings: "Ajustes de Bonjourr",
          close: "Cerrar",
          morning: "Buenos días",
          afternoon: "Buenas tardes",
          evening: "Buenas noches",
          searchPlaceholder: "Buscar en la web o escribir una dirección…",
          secGeneral: "General",
          secBackground: "Fondo",
          secTime: "Hora y Fecha",
          secGreeting: "Saludo y Clima",
          secSearch: "Búsqueda",
          secLinks: "Enlaces rápidos",
          secQuotes: "Citas",
          secNotes: "Notas",
          secPomodoro: "Pomodoro",
          secCss: "CSS personalizado y Copia",
          lang: "Idioma",
          dark: "Tema",
          tabTitle: "Título de pestaña",
          font: "Fuente",
          weight: "Grosor",
          scale: "Escala",
          gap: "Espaciado",
          layout: "Columnas",
          hideBtn: "Ocultar botón ajustes",
          bgType: "Tipo",
          bgTheme: "Tema Fjor",
          bgColor: "Color",
          bgGradient: "Degradado",
          bgUrl: "URL imagen",
          blur: "Desenfoque",
          brightness: "Brillo",
          dim: "Viñeta oscura",
          show: "Mostrar",
          clockStyle: "Estilo",
          digital: "Digital",
          analog: "Analógico",
          analogFace: "Esfera",
          ampm: "12 horas",
          seconds: "Segundos",
          clockSize: "Tamaño reloj",
          showDate: "Fecha",
          dateFormat: "Formato fecha",
          worldClocks: "Relojes mundiales",
          addZone: "Añadir zona",
          name: "Nombre",
          greetingSize: "Tamaño saludo",
          weather: "Clima (Open-Meteo)",
          city: "Ciudad",
          fetchWeather: "Actualizar",
          unit: "Unidad",
          detail: "Detalle",
          engine: "Buscador",
          customTpl: "Plantilla ({})",
          placeholder: "Placeholder",
          newTab: "Abrir en pestaña nueva",
          width: "Ancho",
          opacity: "Opacidad",
          linkStyle: "Estilo iconos",
          cols: "Columnas",
          showTitles: "Mostrar títulos",
          showAdd: "Mostrar botón +",
          addLink: "Añadir enlace",
          category: "Categoría",
          alwaysAuthor: "Mostrar siempre autor",
          customQuotes: "Citas propias (Cita — Autor)",
          nextQuote: "Siguiente cita",
          notes: "Notas",
          notesPh: "- [ ] Tarea\nNotas rápidas…",
          checklist: "Checklist",
          editMode: "Editar",
          align: "Alineación",
          pomoFocus: "Enfoque",
          pomoShort: "Descanso",
          pomoLong: "Descanso largo",
          start: "Iniciar",
          pause: "Pausa",
          reset: "Reiniciar",
          customCss: "CSS personalizado",
          exportJson: "Exportar JSON",
          importJson: "Importar JSON",
          apply: "Aplicar",
          copy: "Copiar",
          copied: "Copiado",
          resetAll: "Restablecer Bonjourr",
          confirmReset: "Confirmar restablecimiento",
          weatherOffline: "Clima no disponible",
          saved: "Guardado"
        },
        de: {
          title: "Bonjourr",
          settings: "Bonjourr Einstellungen",
          close: "Schließen",
          morning: "Guten Morgen",
          afternoon: "Guten Tag",
          evening: "Guten Abend",
          searchPlaceholder: "Im Web suchen oder Adresse eingeben…",
          secGeneral: "Allgemein",
          secBackground: "Hintergrund",
          secTime: "Uhr & Datum",
          secGreeting: "Begrüßung & Wetter",
          secSearch: "Suchleiste",
          secLinks: "Schnelllinks",
          secQuotes: "Zitate",
          secNotes: "Notizen",
          secPomodoro: "Pomodoro",
          secCss: "Eigenes CSS & Backup",
          lang: "Sprache",
          dark: "Design",
          tabTitle: "Tab-Titel",
          font: "Schriftart",
          weight: "Stärke",
          scale: "Skalierung",
          gap: "Abstand",
          layout: "Spalten",
          hideBtn: "Einstellungsknopf ausblenden",
          bgType: "Typ",
          bgTheme: "Fjor Theme",
          bgColor: "Farbe",
          bgGradient: "Verlauf",
          bgUrl: "Bild-URL",
          blur: "Unschärfe",
          brightness: "Helligkeit",
          dim: "Vignette",
          show: "Aktiv",
          clockStyle: "Stil",
          digital: "Digital",
          analog: "Analog",
          analogFace: "Zifferblatt",
          ampm: "12h-Format",
          seconds: "Sekunden",
          clockSize: "Uhrgröße",
          showDate: "Datum",
          dateFormat: "Datumsformat",
          worldClocks: "Weltuhren",
          addZone: "Zeitzone",
          name: "Name",
          greetingSize: "Begrüßungsgröße",
          weather: "Wetter (Open-Meteo)",
          city: "Stadt",
          fetchWeather: "Laden",
          unit: "Einheit",
          detail: "Detail",
          engine: "Suchmaschine",
          customTpl: "Vorlage ({})",
          placeholder: "Platzhalter",
          newTab: "In neuem Tab öffnen",
          width: "Breite",
          opacity: "Deckkraft",
          linkStyle: "Icon-Stil",
          cols: "Spalten",
          showTitles: "Titel zeigen",
          showAdd: "+ Knopf zeigen",
          addLink: "Link hinzufügen",
          category: "Kategorie",
          alwaysAuthor: "Autor immer zeigen",
          customQuotes: "Eigene Zitate (Zitat — Autor)",
          nextQuote: "Nächstes Zitat",
          notes: "Notizen",
          notesPh: "- [ ] Aufgabe\nSchnelle Notiz…",
          checklist: "Checkliste",
          editMode: "Bearbeiten",
          align: "Ausrichtung",
          pomoFocus: "Fokus",
          pomoShort: "Kurze Pause",
          pomoLong: "Lange Pause",
          start: "Start",
          pause: "Pause",
          reset: "Zurücksetzen",
          customCss: "Eigenes CSS",
          exportJson: "JSON exportieren",
          importJson: "JSON importieren",
          apply: "Anwenden",
          copy: "Kopieren",
          copied: "Kopiert",
          resetAll: "Bonjourr zurücksetzen",
          confirmReset: "Zurücksetzen bestätigen",
          weatherOffline: "Wetter nicht verfügbar",
          saved: "Gespeichert"
        }
      };

      function makeDefaults() {
        return {
          general: {
            lang: "auto",
            dark: "auto",
            tabTitle: "Bonjourr",
            font: "system",
            fontWeight: "500",
            uiScale: 1.0,
            gridGap: 20,
            columns: 1,
            hideSettingsIcon: false
          },
          background: {
            type: "theme",
            color: "#1b1720",
            gradient: "aurora",
            url: "",
            blur: 0,
            brightness: 100,
            dimOverlay: false
          },
          clock: {
            show: true,
            style: "digital",
            analogFace: "ticks",
            ampm: false,
            seconds: false,
            size: 1.0,
            showDate: true,
            dateFormat: "auto",
            worldClocks: []
          },
          greeting: {
            show: true,
            name: "",
            size: 1.0
          },
          weather: {
            show: false,
            city: "Lyon",
            unit: "C",
            detailed: false,
            cache: null
          },
          search: {
            show: true,
            engine: "fjor",
            customTemplate: "https://duckduckgo.com/?q={}",
            placeholder: "",
            newTab: false,
            width: 560,
            opacity: 0.16
          },
          links: {
            show: true,
            style: "large",
            columns: 5,
            showTitles: true,
            newTab: false,
            showAdd: true,
            items: [
              { title: "DuckDuckGo", url: "https://duckduckgo.com", icon: "" },
              { title: "GitHub", url: "https://github.com", icon: "" },
              { title: "Docs.rs", url: "https://docs.rs", icon: "" },
              { title: "Wikipedia", url: "https://fr.wikipedia.org", icon: "" }
            ]
          },
          quotes: {
            show: false,
            category: "classic",
            alwaysAuthor: false,
            customList: "",
            index: 0
          },
          notes: {
            show: false,
            text: "- [ ] Focus on what matters\n",
            checklistMode: false,
            align: "left",
            width: 440,
            opacity: 0.16
          },
          pomodoro: {
            show: false,
            focusMin: 25,
            shortMin: 5,
            longMin: 15
          },
          customCss: ""
        };
      }

      function deepMerge(target, src) {
        if (!src || typeof src !== "object" || Array.isArray(src)) return target;
        const out = Object.assign({}, target);
        for (const k of Object.keys(src)) {
          const val = src[k];
          if (val !== undefined && val !== null) {
            if (typeof val === "object" && !Array.isArray(val) && typeof target[k] === "object" && !Array.isArray(target[k])) {
              out[k] = deepMerge(target[k], val);
            } else {
              out[k] = val;
            }
          }
        }
        return out;
      }

      let cfg = deepMerge(makeDefaults(), SAVED_DATA);
      let drawerOpen = false;
      let quoteIndex = Number(cfg.quotes.index || 0);
      let weatherStatusMsg = "";
      let resetArmedUntil = 0;
      let saveTimer = null;

      // Ephemeral Pomodoro timer state
      let pomoMode = "focus";
      let pomoRunning = false;
      let pomoRemaining = Math.max(1, Number(cfg.pomodoro.focusMin || 25)) * 60;
      let pomoInterval = null;

      function activeLang() {
        const l = cfg.general.lang === "auto" ? FJOR_LANG : cfg.general.lang;
        return I18N[l] ? l : "en";
      }
      function L() {
        return I18N[activeLang()] || I18N.en;
      }
      function saveConfig() {
        clearTimeout(saveTimer);
        saveTimer = setTimeout(function() {
          if (window.ipc && window.ipc.postMessage) {
            window.ipc.postMessage("ext_storage:bonjourr:" + JSON.stringify(cfg));
          }
        }, 220);
      }

      function navigateTo(raw, inNewTab) {
        if (!raw || !window.ipc || !window.ipc.postMessage) return;
        window.ipc.postMessage((inNewTab ? "open_tab:" : "navigate:") + raw);
      }

      function resolveSearchDestination(query) {
        const trimmed = query.trim();
        if (!trimmed) return "";
        if (cfg.search.engine === "fjor" || trimmed.startsWith("http://") || trimmed.startsWith("https://") || trimmed.startsWith("!")) {
          return trimmed;
        }
        const tpl = cfg.search.engine === "custom"
          ? (cfg.search.customTemplate || "https://duckduckgo.com/?q={}")
          : (SEARCH_ENGINES[cfg.search.engine] && SEARCH_ENGINES[cfg.search.engine].tpl);
        if (!tpl) return trimmed;
        return tpl.includes("{}") ? tpl.replace("{}", encodeURIComponent(trimmed)) : (tpl + encodeURIComponent(trimmed));
      }

      function applyAppearanceAndBackground() {
        const root = document.documentElement;
        const body = document.body;
        const darkMode = cfg.general.dark === "dark" ? true : (cfg.general.dark === "light" ? false : FJOR_DARK);
        body.classList.toggle("theme-dark", darkMode);
        body.classList.toggle("theme-light", !darkMode);
        body.classList.toggle("hide-fab", Boolean(cfg.general.hideSettingsIcon));
        document.title = (cfg.general.tabTitle || "Bonjourr").trim() || "Bonjourr";

        root.style.setProperty("--font-stack", FONTS[cfg.general.font] || FONTS.system);
        root.style.setProperty("--font-weight", String(cfg.general.fontWeight || "500"));
        root.style.setProperty("--ui-scale", String(cfg.general.uiScale || 1));
        root.style.setProperty("--grid-gap", String(cfg.general.gridGap || 20) + "px");
        root.style.setProperty("--clock-scale", String(cfg.clock.size || 1));
        root.style.setProperty("--greeting-scale", String(cfg.greeting.size || 1));
        root.style.setProperty("--search-width", String(cfg.search.width || 560) + "px");
        root.style.setProperty("--search-alpha", String(cfg.search.opacity ?? 0.16));
        root.style.setProperty("--links-cols", String(cfg.links.columns || 4));
        root.style.setProperty("--notes-width", String(cfg.notes.width || 440) + "px");
        root.style.setProperty("--notes-alpha", String(cfg.notes.opacity ?? 0.16));
        root.style.setProperty("--bg-blur", String(cfg.background.blur || 0) + "px");
        root.style.setProperty("--bg-brightness", String(cfg.background.brightness ?? 100) + "%");

        const bgLayer = document.getElementById("bg-layer");
        const bgType = cfg.background.type || "theme";
        body.classList.toggle("custom-bg", bgType !== "theme");
        body.classList.toggle("has-dim", Boolean(cfg.background.dimOverlay));
        body.classList.remove("light-surface");

        if (bgType === "theme") {
          bgLayer.style.background = "none";
          bgLayer.style.backgroundImage = "none";
          root.style.setProperty("--bg", "var(--theme-bg)");
        } else if (bgType === "color") {
          bgLayer.style.backgroundImage = "none";
          bgLayer.style.background = cfg.background.color || "#1b1720";
          root.style.setProperty("--bg", cfg.background.color || "#1b1720");
        } else if (bgType === "gradient") {
          const grad = GRADIENTS.find(g => g.id === cfg.background.gradient) || GRADIENTS[0];
          bgLayer.style.background = grad.css;
          root.style.setProperty("--bg", "transparent");
          if (grad.light) body.classList.add("light-surface");
        } else if (bgType === "url") {
          const safeUrl = (cfg.background.url || "").replace(/["\n\r]/g, "");
          bgLayer.style.background = "#121016";
          bgLayer.style.backgroundImage = safeUrl ? 'url("' + safeUrl + '")' : "none";
          bgLayer.style.backgroundSize = "cover";
          bgLayer.style.backgroundPosition = "center";
          root.style.setProperty("--bg", "#121016");
        }

        const stage = document.getElementById("stage");
        stage.classList.remove("cols-2", "cols-3");
        if (Number(cfg.general.columns) === 2) stage.classList.add("cols-2");
        if (Number(cfg.general.columns) === 3) stage.classList.add("cols-3");

        document.getElementById("bonjourr-custom-css").textContent = cfg.customCss || "";
      }

      function buildAnalogMarks() {
        const g = document.getElementById("analog-marks");
        g.innerHTML = "";
        const face = cfg.clock.analogFace || "ticks";
        if (face === "none") return;
        const ns = "http://www.w3.org/2000/svg";
        for (let i = 1; i <= 12; i++) {
          const rad = (i * 30 - 90) * Math.PI / 180;
          if (face === "ticks") {
            const r1 = (i % 3 === 0) ? 45 : 48;
            const r2 = 52;
            const line = document.createElementNS(ns, "line");
            line.setAttribute("class", "tick");
            line.setAttribute("x1", (60 + r1 * Math.cos(rad)).toFixed(2));
            line.setAttribute("y1", (60 + r1 * Math.sin(rad)).toFixed(2));
            line.setAttribute("x2", (60 + r2 * Math.cos(rad)).toFixed(2));
            line.setAttribute("y2", (60 + r2 * Math.sin(rad)).toFixed(2));
            line.setAttribute("stroke-width", (i % 3 === 0) ? "2" : "1.1");
            g.appendChild(line);
          } else if (face === "numbers") {
            const tx = document.createElementNS(ns, "text");
            tx.setAttribute("class", "dial-num");
            tx.setAttribute("x", (60 + 42 * Math.cos(rad)).toFixed(2));
            tx.setAttribute("y", (60 + 42 * Math.sin(rad)).toFixed(2));
            tx.textContent = String(i);
            g.appendChild(tx);
          }
        }
      }

      function updateClockAndGreeting() {
        const now = new Date();
        const t = L();
        const lang = activeLang();
        const hero = document.getElementById("hero-section");
        const dig = document.getElementById("digital-clock");
        const ana = document.getElementById("analog-clock");
        const dateEl = document.getElementById("date-line");
        const wcWrap = document.getElementById("world-clocks");

        const showAnyHero = cfg.clock.show || cfg.clock.showDate || (cfg.clock.worldClocks && cfg.clock.worldClocks.length > 0);
        hero.classList.toggle("hidden", !showAnyHero);

        if (cfg.clock.show) {
          const isAnalog = cfg.clock.style === "analog";
          dig.classList.toggle("hidden", isAnalog);
          ana.classList.toggle("hidden", !isAnalog);
          if (isAnalog) {
            const sec = now.getSeconds();
            const min = now.getMinutes() + sec / 60;
            const hr = (now.getHours() % 12) + min / 60;
            document.getElementById("hand-hour").setAttribute("transform", "rotate(" + (hr * 30).toFixed(2) + " 60 60)");
            document.getElementById("hand-min").setAttribute("transform", "rotate(" + (min * 6).toFixed(2) + " 60 60)");
            const secHand = document.getElementById("hand-sec");
            secHand.classList.toggle("hidden", !cfg.clock.seconds);
            secHand.setAttribute("transform", "rotate(" + (sec * 6) + " 60 60)");
          } else {
            let h = now.getHours();
            let suffix = "";
            if (cfg.clock.ampm) {
              suffix = h >= 12 ? "PM" : "AM";
              h = h % 12 || 12;
            }
            const hh = cfg.clock.ampm ? String(h) : String(h).padStart(2, "0");
            const mm = String(now.getMinutes()).padStart(2, "0");
            const ss = cfg.clock.seconds ? (":" + String(now.getSeconds()).padStart(2, "0")) : "";
            dig.textContent = hh + ":" + mm + ss;
            if (suffix) {
              const span = document.createElement("span");
              span.className = "clock-ampm";
              span.textContent = suffix;
              dig.appendChild(span);
            }
          }
        } else {
          dig.classList.add("hidden");
          ana.classList.add("hidden");
        }

        dateEl.classList.toggle("hidden", !cfg.clock.showDate);
        if (cfg.clock.showDate) {
          const df = cfg.clock.dateFormat || "auto";
          if (df === "iso") {
            dateEl.textContent = now.getFullYear() + "-" + String(now.getMonth() + 1).padStart(2, "0") + "-" + String(now.getDate()).padStart(2, "0");
          } else if (df === "numeric") {
            try { dateEl.textContent = now.toLocaleDateString(lang); } catch (_) { dateEl.textContent = now.toDateString(); }
          } else {
            try {
              dateEl.textContent = now.toLocaleDateString(lang, { weekday: "long", month: "long", day: "numeric" });
            } catch (_) {
              dateEl.textContent = now.toDateString();
            }
          }
        }

        const zones = Array.isArray(cfg.clock.worldClocks) ? cfg.clock.worldClocks : [];
        wcWrap.classList.toggle("hidden", zones.length === 0);
        wcWrap.innerHTML = "";
        for (const tz of zones) {
          const pill = document.createElement("div");
          pill.className = "world-pill";
          let timeStr = "--:--";
          try {
            timeStr = new Intl.DateTimeFormat(lang, {
              timeZone: tz,
              hour: "2-digit",
              minute: "2-digit",
              hour12: Boolean(cfg.clock.ampm)
            }).format(now);
          } catch (_) {}
          const label = tz.includes("/") ? tz.split("/").pop().replace(/_/g, " ") : tz;
          const s1 = document.createElement("span");
          s1.className = "wc-zone";
          s1.textContent = label;
          const s2 = document.createElement("span");
          s2.className = "wc-time";
          s2.textContent = timeStr;
          pill.appendChild(s1);
          pill.appendChild(s2);
          wcWrap.appendChild(pill);
        }

        const gw = document.getElementById("greeting-weather-section");
        const gEl = document.getElementById("greeting-text");
        gw.classList.toggle("hidden", !cfg.greeting.show && !cfg.weather.show);
        gEl.classList.toggle("hidden", !cfg.greeting.show);
        if (cfg.greeting.show) {
          const h = now.getHours();
          let base = t.morning;
          if (lang === "fr") base = h < 18 ? t.morning : t.evening;
          else if (h >= 12 && h < 18 && t.afternoon) base = t.afternoon;
          else if (h >= 18) base = t.evening;
          const name = (cfg.greeting.name || "").trim();
          gEl.textContent = name ? (base + ", " + name) : base;
        }
      }

      function weatherDesc(code) {
        if (code === 0) return "Clear";
        if (code <= 3) return "Cloudy";
        if (code <= 48) return "Fog";
        if (code <= 67) return "Rain";
        if (code <= 77) return "Snow";
        if (code <= 82) return "Showers";
        return "Storm";
      }

      function renderWeather() {
        const chip = document.getElementById("weather-chip");
        chip.classList.toggle("hidden", !cfg.weather.show);
        if (!cfg.weather.show) return;
        const c = cfg.weather.cache;
        const unit = cfg.weather.unit === "F" ? "°F" : "°C";
        if (!c || typeof c.tempC !== "number") {
          chip.textContent = (cfg.weather.city || "Weather") + " · --" + unit;
          return;
        }
        const temp = cfg.weather.unit === "F" ? Math.round(c.tempC * 9 / 5 + 32) : Math.round(c.tempC);
        chip.innerHTML = "";
        const mainSpan = document.createElement("span");
        mainSpan.textContent = (c.city || cfg.weather.city) + " · " + temp + unit + " · " + weatherDesc(c.code);
        chip.appendChild(mainSpan);
        if (cfg.weather.detailed && typeof c.feelsC === "number") {
          const feels = cfg.weather.unit === "F" ? Math.round(c.feelsC * 9 / 5 + 32) : Math.round(c.feelsC);
          const subSpan = document.createElement("span");
          subSpan.className = "w-sub";
          subSpan.textContent = "(" + feels + unit + ", " + (c.humidity ?? "--") + "%)";
          chip.appendChild(subSpan);
        }
      }

      async function fetchWeatherNow() {
        const city = (cfg.weather.city || "").trim();
        if (!city) return;
        weatherStatusMsg = "…";
        if (drawerOpen) renderDrawer();
        try {
          const geoRes = await fetch("https://geocoding-api.open-meteo.com/v1/search?count=1&format=json&name=" + encodeURIComponent(city));
          const geoJson = await geoRes.json();
          const place = geoJson && geoJson.results && geoJson.results[0];
          if (!place) throw new Error("not found");
          const wxUrl = "https://api.open-meteo.com/v1/forecast?latitude=" + place.latitude + "&longitude=" + place.longitude + "&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code";
          const wxRes = await fetch(wxUrl);
          const wxJson = await wxRes.json();
          const cur = wxJson && wxJson.current;
          if (!cur) throw new Error("no data");
          cfg.weather.cache = {
            city: place.name,
            tempC: cur.temperature_2m,
            feelsC: cur.apparent_temperature,
            humidity: cur.relative_humidity_2m,
            code: cur.weather_code,
            ts: Date.now()
          };
          weatherStatusMsg = L().saved;
          saveConfig();
          renderWeather();
        } catch (_) {
          weatherStatusMsg = L().weatherOffline;
        }
        if (drawerOpen) renderDrawer();
      }

      function renderSearch() {
        const sec = document.getElementById("search-section");
        const input = document.getElementById("bonjourr-search");
        sec.classList.toggle("hidden", !cfg.search.show);
        const customPh = (cfg.search.placeholder || "").trim();
        input.placeholder = customPh || L().searchPlaceholder;
      }

      function domainFromUrl(rawUrl) {
        try { return new URL(rawUrl).hostname.replace(/^www\./, ""); } catch (_) { return ""; }
      }

      function renderLinks() {
        const sec = document.getElementById("links-section");
        const grid = document.getElementById("links-grid");
        sec.classList.toggle("hidden", !cfg.links.show);
        if (!cfg.links.show) return;

        grid.className = "links-grid style-" + (cfg.links.style || "large");
        grid.innerHTML = "";
        const items = Array.isArray(cfg.links.items) ? cfg.links.items : [];
        items.forEach(function(item) {
          const tile = document.createElement("a");
          tile.className = "link-tile" + (cfg.links.showTitles ? "" : " no-title");
          tile.href = item.url || "#";
          tile.title = (item.title || item.url || "");
          tile.addEventListener("click", function(e) {
            e.preventDefault();
            navigateTo(item.url, Boolean(cfg.links.newTab));
          });

          const box = document.createElement("div");
          box.className = "link-icon-box";
          const customIcon = (item.icon || "").trim();
          const labelFallback = customIcon || ((item.title || domainFromUrl(item.url) || "?").trim().charAt(0).toUpperCase());
          const mono = document.createElement("span");
          mono.className = "link-monogram";
          mono.textContent = labelFallback;
          box.appendChild(mono);

          if (!customIcon && cfg.links.style !== "text") {
            const host = domainFromUrl(item.url);
            if (host) {
              const im = document.createElement("img");
              im.className = "link-icon-img";
              im.alt = "";
              im.src = "https://" + host + "/favicon.ico";
              im.addEventListener("load", function() { mono.style.display = "none"; });
              im.addEventListener("error", function() { im.remove(); });
              box.appendChild(im);
            }
          }

          const lbl = document.createElement("span");
          lbl.className = "link-label";
          lbl.textContent = item.title || domainFromUrl(item.url) || item.url;
          tile.appendChild(box);
          tile.appendChild(lbl);
          grid.appendChild(tile);
        });

        if (cfg.links.showAdd) {
          const addBtn = document.createElement("button");
          addBtn.type = "button";
          addBtn.className = "link-tile link-add-tile" + (cfg.links.showTitles ? "" : " no-title");
          addBtn.innerHTML = '<div class="link-icon-box"><span class="link-monogram">+</span></div><span class="link-label">' + L().addLink + '</span>';
          addBtn.addEventListener("click", function() {
            const pop = document.getElementById("quick-add-pop");
            pop.classList.toggle("hidden");
            if (!pop.classList.contains("hidden")) {
              document.getElementById("qa-title").focus();
            }
          });
          grid.appendChild(addBtn);
        }
      }

      function renderNotes() {
        const sec = document.getElementById("notes-section");
        sec.classList.toggle("hidden", !cfg.notes.show);
        if (!cfg.notes.show) return;
        const t = L();
        document.getElementById("notes-title-lbl").textContent = t.notes;
        const modeBtn = document.getElementById("notes-mode-btn");
        modeBtn.textContent = cfg.notes.checklistMode ? t.editMode : t.checklist;

        const ta = document.getElementById("notes-textarea");
        const cl = document.getElementById("notes-checklist");
        ta.placeholder = t.notesPh;
        ta.value = cfg.notes.text || "";
        ta.className = "notes-textarea align-" + (cfg.notes.align || "left");

        if (cfg.notes.checklistMode) {
          ta.classList.add("hidden");
          cl.classList.remove("hidden");
          cl.innerHTML = "";
          const lines = (cfg.notes.text || "").split("\n");
          lines.forEach(function(line, idx) {
            const m = line.match(/^\s*-\s*\[( |x|X)\]\s*(.*)$/);
            const row = document.createElement("label");
            row.className = "note-check-row" + (m && m[1].toLowerCase() === "x" ? " done" : "");
            if (m) {
              const cb = document.createElement("input");
              cb.type = "checkbox";
              cb.checked = m[1].toLowerCase() === "x";
              cb.addEventListener("change", function() {
                lines[idx] = "- [" + (cb.checked ? "x" : " ") + "] " + m[2];
                cfg.notes.text = lines.join("\n");
                saveConfig();
                renderNotes();
              });
              const span = document.createElement("span");
              span.textContent = m[2];
              row.appendChild(cb);
              row.appendChild(span);
            } else {
              const span = document.createElement("span");
              span.textContent = line || " ";
              row.appendChild(span);
            }
            cl.appendChild(row);
          });
        } else {
          ta.classList.remove("hidden");
          cl.classList.add("hidden");
        }
      }

      function renderPomodoro() {
        const sec = document.getElementById("pomodoro-section");
        sec.classList.toggle("hidden", !cfg.pomodoro.show);
        if (!cfg.pomodoro.show) return;
        const t = L();
        document.getElementById("pomo-mode-focus").textContent = t.pomoFocus;
        document.getElementById("pomo-mode-short").textContent = t.pomoShort;
        document.getElementById("pomo-mode-long").textContent = t.pomoLong;
        document.querySelectorAll("[data-pomo-mode]").forEach(function(btn) {
          btn.classList.toggle("active", btn.getAttribute("data-pomo-mode") === pomoMode);
        });
        const mins = Math.floor(pomoRemaining / 60);
        const secs = pomoRemaining % 60;
        document.getElementById("pomo-display").textContent = String(mins).padStart(2, "0") + ":" + String(secs).padStart(2, "0");
        document.getElementById("pomo-toggle-btn").textContent = pomoRunning ? t.pause : t.start;
        document.getElementById("pomo-reset-btn").textContent = t.reset;
      }

      function setPomodoroMode(mode) {
        pomoMode = mode;
        pomoRunning = false;
        clearInterval(pomoInterval);
        pomoInterval = null;
        if (mode === "focus") pomoRemaining = Math.max(1, Number(cfg.pomodoro.focusMin || 25)) * 60;
        else if (mode === "short") pomoRemaining = Math.max(1, Number(cfg.pomodoro.shortMin || 5)) * 60;
        else pomoRemaining = Math.max(1, Number(cfg.pomodoro.longMin || 15)) * 60;
        renderPomodoro();
      }

      function renderQuotes() {
        const sec = document.getElementById("quotes-section");
        sec.classList.toggle("hidden", !cfg.quotes.show);
        if (!cfg.quotes.show) return;
        sec.classList.toggle("always-author", Boolean(cfg.quotes.alwaysAuthor));
        let pool = QUOTES_BY_CAT[cfg.quotes.category] || QUOTES_BY_CAT.classic;
        if (cfg.quotes.category === "custom") {
          const parsed = (cfg.quotes.customList || "")
            .split("\n")
            .map(s => s.trim())
            .filter(Boolean)
            .map(line => {
              const sep = line.includes("—") ? "—" : (line.includes(" - ") ? " - " : null);
              if (sep) {
                const i = line.lastIndexOf(sep);
                return [line.slice(0, i).trim(), line.slice(i + sep.length).trim()];
              }
              return [line, ""];
            });
          if (parsed.length > 0) pool = parsed;
        }
        const entry = pool[Math.abs(quoteIndex) % pool.length];
        document.getElementById("quote-text").textContent = "“" + entry[0] + "”";
        document.getElementById("quote-author").textContent = entry[1] ? ("— " + entry[1]) : "";
      }

      function renderAll() {
        applyAppearanceAndBackground();
        buildAnalogMarks();
        updateClockAndGreeting();
        renderWeather();
        renderSearch();
        renderLinks();
        renderNotes();
        renderPomodoro();
        renderQuotes();
      }

      /* ---------------- Settings Drawer Builder ---------------- */
      function el(tag, cls, text) {
        const node = document.createElement(tag);
        if (cls) node.className = cls;
        if (text !== undefined) node.textContent = text;
        return node;
      }

      function makeSwitch(checked, onToggle) {
        const sw = el("button", "switch" + (checked ? " on" : ""));
        sw.type = "button";
        sw.addEventListener("click", function() {
          onToggle(!checked);
          saveConfig();
          renderAll();
          renderDrawer();
        });
        return sw;
      }

      function makePills(options, current, onPick) {
        const g = el("div", "pill-group");
        options.forEach(function(opt) {
          const b = el("button", "btn" + (String(opt[0]) === String(current) ? " active" : ""), opt[1]);
          b.type = "button";
          b.addEventListener("click", function() {
            onPick(opt[0]);
            saveConfig();
            renderAll();
            renderDrawer();
          });
          g.appendChild(b);
        });
        return g;
      }

      function makeRange(min, max, step, val, onInput) {
        const r = el("input", "ctrl-range");
        r.type = "range";
        r.min = String(min);
        r.max = String(max);
        r.step = String(step);
        r.value = String(val);
        r.addEventListener("input", function() {
          onInput(Number(r.value));
          saveConfig();
          renderAll();
        });
        return r;
      }

      function makeText(val, ph, onChange) {
        const i = el("input", "ctrl-input");
        i.type = "text";
        i.value = val || "";
        if (ph) i.placeholder = ph;
        i.addEventListener("input", function() {
          onChange(i.value);
          saveConfig();
          renderAll();
        });
        return i;
      }

      function renderDrawer() {
        const t = L();
        document.getElementById("drawer-title").textContent = t.settings;
        document.getElementById("drawer-close").textContent = "✕";
        const body = document.getElementById("drawer-body");
        body.innerHTML = "";

        // 1. General
        const sGen = el("div", "sec-card");
        sGen.appendChild(el("div", "sec-title", t.secGeneral));
        const rLang = el("div", "field-col");
        rLang.appendChild(el("span", "", t.lang));
        rLang.appendChild(makePills([["auto", "Auto"], ["fr", "FR"], ["en", "EN"], ["es", "ES"], ["de", "DE"]], cfg.general.lang, v => { cfg.general.lang = v; }));
        sGen.appendChild(rLang);

        const rDark = el("div", "field-row");
        rDark.appendChild(el("span", "", t.dark));
        rDark.appendChild(makePills([["auto", "Auto"], ["dark", "Dark"], ["light", "Light"]], cfg.general.dark, v => { cfg.general.dark = v; }));
        sGen.appendChild(rDark);

        const rTab = el("div", "field-col");
        rTab.appendChild(el("span", "", t.tabTitle));
        rTab.appendChild(makeText(cfg.general.tabTitle, "Bonjourr", v => { cfg.general.tabTitle = v; }));
        sGen.appendChild(rTab);

        const rFont = el("div", "field-col");
        rFont.appendChild(el("span", "", t.font));
        rFont.appendChild(makePills([["system", "System"], ["serif", "Serif"], ["mono", "Mono"], ["geometric", "Geometric"], ["rounded", "Rounded"]], cfg.general.font, v => { cfg.general.font = v; }));
        sGen.appendChild(rFont);

        const rW = el("div", "field-row");
        rW.appendChild(el("span", "", t.weight));
        rW.appendChild(makePills([["300", "300"], ["400", "400"], ["500", "500"], ["600", "600"]], cfg.general.fontWeight, v => { cfg.general.fontWeight = v; }));
        sGen.appendChild(rW);

        const rScale = el("div", "field-row");
        rScale.appendChild(el("span", "", t.scale));
        rScale.appendChild(makeRange(0.8, 1.3, 0.05, cfg.general.uiScale, v => { cfg.general.uiScale = v; }));
        sGen.appendChild(rScale);

        const rCols = el("div", "field-row");
        rCols.appendChild(el("span", "", t.layout));
        rCols.appendChild(makePills([[1, "1"], [2, "2"], [3, "3"]], cfg.general.columns, v => { cfg.general.columns = Number(v); }));
        sGen.appendChild(rCols);

        const rHide = el("div", "field-row");
        rHide.appendChild(el("span", "", t.hideBtn));
        rHide.appendChild(makeSwitch(cfg.general.hideSettingsIcon, v => { cfg.general.hideSettingsIcon = v; }));
        sGen.appendChild(rHide);
        body.appendChild(sGen);

        // 2. Background
        const sBg = el("div", "sec-card");
        sBg.appendChild(el("div", "sec-title", t.secBackground));
        const rBgT = el("div", "field-col");
        rBgT.appendChild(el("span", "", t.bgType));
        rBgT.appendChild(makePills([["theme", t.bgTheme], ["color", t.bgColor], ["gradient", t.bgGradient], ["url", t.bgUrl]], cfg.background.type, v => { cfg.background.type = v; }));
        sBg.appendChild(rBgT);

        if (cfg.background.type === "color") {
          const rCol = el("div", "field-row");
          rCol.appendChild(el("span", "", t.bgColor));
          const cPick = el("input");
          cPick.type = "color";
          cPick.value = cfg.background.color || "#1b1720";
          cPick.addEventListener("input", function() { cfg.background.color = cPick.value; saveConfig(); renderAll(); });
          rCol.appendChild(cPick);
          sBg.appendChild(rCol);
        } else if (cfg.background.type === "gradient") {
          const gg = el("div", "grad-grid");
          GRADIENTS.forEach(function(g) {
            const sw = el("button", "grad-swatch" + (cfg.background.gradient === g.id ? " active" : ""));
            sw.type = "button";
            sw.title = g.name;
            sw.style.background = g.css;
            sw.addEventListener("click", function() {
              cfg.background.gradient = g.id;
              saveConfig();
              renderAll();
              renderDrawer();
            });
            gg.appendChild(sw);
          });
          sBg.appendChild(gg);
        } else if (cfg.background.type === "url") {
          sBg.appendChild(makeText(cfg.background.url, "https://images.unsplash.com/...", v => { cfg.background.url = v; }));
        }

        const rBlur = el("div", "field-row");
        rBlur.appendChild(el("span", "", t.blur));
        rBlur.appendChild(makeRange(0, 40, 2, cfg.background.blur, v => { cfg.background.blur = v; }));
        sBg.appendChild(rBlur);

        const rBri = el("div", "field-row");
        rBri.appendChild(el("span", "", t.brightness));
        rBri.appendChild(makeRange(20, 120, 5, cfg.background.brightness, v => { cfg.background.brightness = v; }));
        sBg.appendChild(rBri);

        const rDim = el("div", "field-row");
        rDim.appendChild(el("span", "", t.dim));
        rDim.appendChild(makeSwitch(cfg.background.dimOverlay, v => { cfg.background.dimOverlay = v; }));
        sBg.appendChild(rDim);
        body.appendChild(sBg);

        // 3. Time & Date
        const sTime = el("div", "sec-card");
        const stHead = el("div", "sec-title", t.secTime);
        stHead.appendChild(makeSwitch(cfg.clock.show, v => { cfg.clock.show = v; }));
        sTime.appendChild(stHead);

        const rStyle = el("div", "field-row");
        rStyle.appendChild(el("span", "", t.clockStyle));
        rStyle.appendChild(makePills([["digital", t.digital], ["analog", t.analog]], cfg.clock.style, v => { cfg.clock.style = v; }));
        sTime.appendChild(rStyle);

        if (cfg.clock.style === "analog") {
          const rFace = el("div", "field-row");
          rFace.appendChild(el("span", "", t.analogFace));
          rFace.appendChild(makePills([["none", "None"], ["ticks", "Ticks"], ["numbers", "1-12"]], cfg.clock.analogFace, v => { cfg.clock.analogFace = v; }));
          sTime.appendChild(rFace);
        } else {
          const r12 = el("div", "field-row");
          r12.appendChild(el("span", "", t.ampm));
          r12.appendChild(makeSwitch(cfg.clock.ampm, v => { cfg.clock.ampm = v; }));
          sTime.appendChild(r12);
        }

        const rSec = el("div", "field-row");
        rSec.appendChild(el("span", "", t.seconds));
        rSec.appendChild(makeSwitch(cfg.clock.seconds, v => { cfg.clock.seconds = v; }));
        sTime.appendChild(rSec);

        const rCSize = el("div", "field-row");
        rCSize.appendChild(el("span", "", t.clockSize));
        rCSize.appendChild(makeRange(0.7, 1.5, 0.05, cfg.clock.size, v => { cfg.clock.size = v; }));
        sTime.appendChild(rCSize);

        const rDate = el("div", "field-row");
        rDate.appendChild(el("span", "", t.showDate));
        rDate.appendChild(makeSwitch(cfg.clock.showDate, v => { cfg.clock.showDate = v; }));
        sTime.appendChild(rDate);

        if (cfg.clock.showDate) {
          const rDf = el("div", "field-row");
          rDf.appendChild(el("span", "", t.dateFormat));
          rDf.appendChild(makePills([["auto", "Auto"], ["numeric", "12/07"], ["iso", "ISO"]], cfg.clock.dateFormat, v => { cfg.clock.dateFormat = v; }));
          sTime.appendChild(rDf);
        }

        const rWc = el("div", "field-col");
        rWc.appendChild(el("span", "", t.worldClocks));
        const wcList = el("div", "pill-group");
        (cfg.clock.worldClocks || []).forEach(function(tz, idx) {
          const chip = el("button", "btn", tz + " ×");
          chip.type = "button";
          chip.addEventListener("click", function() {
            cfg.clock.worldClocks.splice(idx, 1);
            saveConfig(); renderAll(); renderDrawer();
          });
          wcList.appendChild(chip);
        });
        rWc.appendChild(wcList);
        const wcAddRow = el("div", "pill-group");
        ["UTC", "Europe/Paris", "America/New_York", "Asia/Tokyo"].forEach(function(presetTz) {
          const b = el("button", "btn", "+ " + presetTz.split("/").pop());
          b.type = "button";
          b.addEventListener("click", function() {
            if (!cfg.clock.worldClocks.includes(presetTz)) {
              cfg.clock.worldClocks.push(presetTz);
              saveConfig(); renderAll(); renderDrawer();
            }
          });
          wcAddRow.appendChild(b);
        });
        rWc.appendChild(wcAddRow);
        sTime.appendChild(rWc);
        body.appendChild(sTime);

        // 4. Greeting & Weather
        const sGw = el("div", "sec-card");
        const sgHead = el("div", "sec-title", t.secGreeting);
        sgHead.appendChild(makeSwitch(cfg.greeting.show, v => { cfg.greeting.show = v; }));
        sGw.appendChild(sgHead);

        const rName = el("div", "field-row");
        rName.appendChild(el("span", "", t.name));
        const nameInp = makeText(cfg.greeting.name, "Horus", v => { cfg.greeting.name = v; });
        nameInp.style.width = "160px";
        rName.appendChild(nameInp);
        sGw.appendChild(rName);

        const rWx = el("div", "field-row");
        rWx.appendChild(el("span", "", t.weather));
        rWx.appendChild(makeSwitch(cfg.weather.show, v => { cfg.weather.show = v; if (v && !cfg.weather.cache) fetchWeatherNow(); }));
        sGw.appendChild(rWx);

        if (cfg.weather.show) {
          const rCity = el("div", "field-row");
          const cityInp = makeText(cfg.weather.city, "Lyon", v => { cfg.weather.city = v; });
          const fetchBtn = el("button", "btn active", t.fetchWeather);
          fetchBtn.type = "button";
          fetchBtn.addEventListener("click", fetchWeatherNow);
          rCity.appendChild(cityInp);
          rCity.appendChild(fetchBtn);
          sGw.appendChild(rCity);

          const rUnit = el("div", "field-row");
          rUnit.appendChild(el("span", "", t.unit));
          rUnit.appendChild(makePills([["C", "°C"], ["F", "°F"]], cfg.weather.unit, v => { cfg.weather.unit = v; }));
          sGw.appendChild(rUnit);

          const rDet = el("div", "field-row");
          rDet.appendChild(el("span", "", t.detail));
          rDet.appendChild(makeSwitch(cfg.weather.detailed, v => { cfg.weather.detailed = v; }));
          sGw.appendChild(rDet);

          if (weatherStatusMsg) {
            sGw.appendChild(el("div", "status-msg", weatherStatusMsg));
          }
        }
        body.appendChild(sGw);

        // 5. Search Bar
        const sSearch = el("div", "sec-card");
        const ssHead = el("div", "sec-title", t.secSearch);
        ssHead.appendChild(makeSwitch(cfg.search.show, v => { cfg.search.show = v; }));
        sSearch.appendChild(ssHead);

        const rEng = el("div", "field-col");
        rEng.appendChild(el("span", "", t.engine));
        rEng.appendChild(makePills(Object.keys(SEARCH_ENGINES).map(k => [k, SEARCH_ENGINES[k].label]), cfg.search.engine, v => { cfg.search.engine = v; }));
        sSearch.appendChild(rEng);

        if (cfg.search.engine === "custom") {
          sSearch.appendChild(makeText(cfg.search.customTemplate, "https://duckduckgo.com/?q={}", v => { cfg.search.customTemplate = v; }));
        }

        const rPh = el("div", "field-col");
        rPh.appendChild(el("span", "", t.placeholder));
        rPh.appendChild(makeText(cfg.search.placeholder, L().searchPlaceholder, v => { cfg.search.placeholder = v; }));
        sSearch.appendChild(rPh);

        const rSnt = el("div", "field-row");
        rSnt.appendChild(el("span", "", t.newTab));
        rSnt.appendChild(makeSwitch(cfg.search.newTab, v => { cfg.search.newTab = v; }));
        sSearch.appendChild(rSnt);

        const rSw = el("div", "field-row");
        rSw.appendChild(el("span", "", t.width));
        rSw.appendChild(makeRange(340, 760, 20, cfg.search.width, v => { cfg.search.width = v; }));
        sSearch.appendChild(rSw);

        const rSo = el("div", "field-row");
        rSo.appendChild(el("span", "", t.opacity));
        rSo.appendChild(makeRange(0.05, 0.55, 0.05, cfg.search.opacity, v => { cfg.search.opacity = v; }));
        sSearch.appendChild(rSo);
        body.appendChild(sSearch);

        // 6. Quick Links
        const sLinks = el("div", "sec-card");
        const slHead = el("div", "sec-title", t.secLinks);
        slHead.appendChild(makeSwitch(cfg.links.show, v => { cfg.links.show = v; }));
        sLinks.appendChild(slHead);

        const rLs = el("div", "field-row");
        rLs.appendChild(el("span", "", t.linkStyle));
        rLs.appendChild(makePills([["large", "L"], ["medium", "M"], ["compact", "S"], ["text", "Text"]], cfg.links.style, v => { cfg.links.style = v; }));
        sLinks.appendChild(rLs);

        const rLc = el("div", "field-row");
        rLc.appendChild(el("span", "", t.cols));
        rLc.appendChild(makeRange(2, 8, 1, cfg.links.columns, v => { cfg.links.columns = Number(v); }));
        sLinks.appendChild(rLc);

        const rLt = el("div", "field-row");
        rLt.appendChild(el("span", "", t.showTitles));
        rLt.appendChild(makeSwitch(cfg.links.showTitles, v => { cfg.links.showTitles = v; }));
        sLinks.appendChild(rLt);

        const rLnt = el("div", "field-row");
        rLnt.appendChild(el("span", "", t.newTab));
        rLnt.appendChild(makeSwitch(cfg.links.newTab, v => { cfg.links.newTab = v; }));
        sLinks.appendChild(rLnt);

        const rLadd = el("div", "field-row");
        rLadd.appendChild(el("span", "", t.showAdd));
        rLadd.appendChild(makeSwitch(cfg.links.showAdd, v => { cfg.links.showAdd = v; }));
        sLinks.appendChild(rLadd);

        (cfg.links.items || []).forEach(function(item, idx) {
          const row = el("div", "link-mgr-item");
          row.appendChild(el("span", "link-mgr-meta", (item.title || item.url) + " — " + item.url));
          const acts = el("div", "pill-group");
          const up = el("button", "btn", "↑");
          up.type = "button";
          up.addEventListener("click", function() {
            if (idx > 0) {
              const tmp = cfg.links.items[idx - 1];
              cfg.links.items[idx - 1] = cfg.links.items[idx];
              cfg.links.items[idx] = tmp;
              saveConfig(); renderAll(); renderDrawer();
            }
          });
          const dn = el("button", "btn", "↓");
          dn.type = "button";
          dn.addEventListener("click", function() {
            if (idx + 1 < cfg.links.items.length) {
              const tmp = cfg.links.items[idx + 1];
              cfg.links.items[idx + 1] = cfg.links.items[idx];
              cfg.links.items[idx] = tmp;
              saveConfig(); renderAll(); renderDrawer();
            }
          });
          const del = el("button", "btn danger", "×");
          del.type = "button";
          del.addEventListener("click", function() {
            cfg.links.items.splice(idx, 1);
            saveConfig(); renderAll(); renderDrawer();
          });
          acts.appendChild(up); acts.appendChild(dn); acts.appendChild(del);
          row.appendChild(acts);
          sLinks.appendChild(row);
        });

        const addForm = el("div", "pill-group");
        const nTitle = el("input", "ctrl-input"); nTitle.placeholder = "Title"; nTitle.style.width = "100px";
        const nUrl = el("input", "ctrl-input"); nUrl.placeholder = "https://..."; nUrl.style.width = "140px";
        const nIcon = el("input", "ctrl-input"); nIcon.placeholder = "★"; nIcon.style.width = "48px";
        const nBtn = el("button", "btn active", "+");
        nBtn.type = "button";
        nBtn.addEventListener("click", function() {
          const u = nUrl.value.trim();
          if (!u) return;
          const fixedUrl = u.includes("://") ? u : ("https://" + u);
          cfg.links.items.push({ title: nTitle.value.trim() || domainFromUrl(fixedUrl), url: fixedUrl, icon: nIcon.value.trim() });
          saveConfig(); renderAll(); renderDrawer();
        });
        addForm.appendChild(nTitle); addForm.appendChild(nUrl); addForm.appendChild(nIcon); addForm.appendChild(nBtn);
        sLinks.appendChild(addForm);
        body.appendChild(sLinks);

        // 7. Quotes
        const sQuo = el("div", "sec-card");
        const sqHead = el("div", "sec-title", t.secQuotes);
        sqHead.appendChild(makeSwitch(cfg.quotes.show, v => { cfg.quotes.show = v; }));
        sQuo.appendChild(sqHead);

        const rQc = el("div", "field-col");
        rQc.appendChild(el("span", "", t.category));
        rQc.appendChild(makePills([["classic", "Classic"], ["stoic", "Stoic"], ["craft", "Craft"], ["custom", "Custom"]], cfg.quotes.category, v => { cfg.quotes.category = v; }));
        sQuo.appendChild(rQc);

        const rQa = el("div", "field-row");
        rQa.appendChild(el("span", "", t.alwaysAuthor));
        rQa.appendChild(makeSwitch(cfg.quotes.alwaysAuthor, v => { cfg.quotes.alwaysAuthor = v; }));
        sQuo.appendChild(rQa);

        if (cfg.quotes.category === "custom") {
          const rQt = el("div", "field-col");
          rQt.appendChild(el("span", "", t.customQuotes));
          const qTa = el("textarea", "ctrl-textarea");
          qTa.value = cfg.quotes.customList || "";
          qTa.addEventListener("input", function() { cfg.quotes.customList = qTa.value; saveConfig(); renderQuotes(); });
          rQt.appendChild(qTa);
          sQuo.appendChild(rQt);
        }
        const nextQ = el("button", "btn", t.nextQuote);
        nextQ.type = "button";
        nextQ.addEventListener("click", function() {
          quoteIndex += 1;
          cfg.quotes.index = quoteIndex;
          saveConfig(); renderQuotes();
        });
        sQuo.appendChild(nextQ);
        body.appendChild(sQuo);

        // 8. Notes
        const sNotes = el("div", "sec-card");
        const snHead = el("div", "sec-title", t.secNotes);
        snHead.appendChild(makeSwitch(cfg.notes.show, v => { cfg.notes.show = v; }));
        sNotes.appendChild(snHead);

        const rNa = el("div", "field-row");
        rNa.appendChild(el("span", "", t.align));
        rNa.appendChild(makePills([["left", "Left"], ["center", "Center"], ["right", "Right"]], cfg.notes.align, v => { cfg.notes.align = v; }));
        sNotes.appendChild(rNa);

        const rNw = el("div", "field-row");
        rNw.appendChild(el("span", "", t.width));
        rNw.appendChild(makeRange(280, 640, 20, cfg.notes.width, v => { cfg.notes.width = v; }));
        sNotes.appendChild(rNw);

        const rNo = el("div", "field-row");
        rNo.appendChild(el("span", "", t.opacity));
        rNo.appendChild(makeRange(0.05, 0.55, 0.05, cfg.notes.opacity, v => { cfg.notes.opacity = v; }));
        sNotes.appendChild(rNo);
        body.appendChild(sNotes);

        // 9. Pomodoro
        const sPomo = el("div", "sec-card");
        const spHead = el("div", "sec-title", t.secPomodoro);
        spHead.appendChild(makeSwitch(cfg.pomodoro.show, v => { cfg.pomodoro.show = v; }));
        sPomo.appendChild(spHead);

        [["focusMin", t.pomoFocus, 5, 90], ["shortMin", t.pomoShort, 1, 30], ["longMin", t.pomoLong, 5, 60]].forEach(function(spec) {
          const r = el("div", "field-row");
          r.appendChild(el("span", "", spec[1] + " (" + cfg.pomodoro[spec[0]] + "m)"));
          r.appendChild(makeRange(spec[2], spec[3], 1, cfg.pomodoro[spec[0]], v => {
            cfg.pomodoro[spec[0]] = Number(v);
            if (!pomoRunning) setPomodoroMode(pomoMode);
            renderDrawer();
          }));
          sPomo.appendChild(r);
        });
        body.appendChild(sPomo);

        // 10. Custom CSS & Backup/Reset
        const sCss = el("div", "sec-card");
        sCss.appendChild(el("div", "sec-title", t.secCss));
        const cssTa = el("textarea", "ctrl-textarea");
        cssTa.placeholder = "/* .clock-digital { letter-spacing: -0.02em; } */";
        cssTa.value = cfg.customCss || "";
        cssTa.addEventListener("input", function() {
          cfg.customCss = cssTa.value;
          saveConfig();
          document.getElementById("bonjourr-custom-css").textContent = cfg.customCss;
        });
        sCss.appendChild(cssTa);

        const jsonBox = el("textarea", "ctrl-textarea");
        jsonBox.value = JSON.stringify(cfg, null, 2);
        sCss.appendChild(jsonBox);

        const bkBtns = el("div", "pill-group");
        const copyBtn = el("button", "btn", t.copy + " JSON");
        copyBtn.type = "button";
        copyBtn.addEventListener("click", function() {
          jsonBox.value = JSON.stringify(cfg, null, 2);
          if (navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(jsonBox.value).catch(() => {});
          }
          copyBtn.textContent = t.copied;
          setTimeout(() => { copyBtn.textContent = t.copy + " JSON"; }, 1200);
        });
        const impBtn = el("button", "btn active", t.importJson);
        impBtn.type = "button";
        impBtn.addEventListener("click", function() {
          try {
            const parsed = JSON.parse(jsonBox.value);
            cfg = deepMerge(makeDefaults(), parsed);
            saveConfig();
            renderAll();
            renderDrawer();
          } catch (_) {
            impBtn.textContent = "JSON invalid";
            setTimeout(() => { impBtn.textContent = t.importJson; }, 1400);
          }
        });
        const rstBtn = el("button", "btn danger", Date.now() < resetArmedUntil ? t.confirmReset : t.resetAll);
        rstBtn.type = "button";
        rstBtn.addEventListener("click", function() {
          const nowTs = Date.now();
          if (nowTs >= resetArmedUntil) {
            resetArmedUntil = nowTs + 4000;
            rstBtn.textContent = t.confirmReset;
            return;
          }
          resetArmedUntil = 0;
          cfg = makeDefaults();
          saveConfig();
          renderAll();
          renderDrawer();
        });
        bkBtns.appendChild(copyBtn); bkBtns.appendChild(impBtn); bkBtns.appendChild(rstBtn);
        sCss.appendChild(bkBtns);
        body.appendChild(sCss);
      }

      function setDrawerOpen(open) {
        drawerOpen = open;
        document.getElementById("settings-drawer").classList.toggle("open", open);
        document.getElementById("settings-drawer").setAttribute("aria-hidden", open ? "false" : "true");
        document.getElementById("drawer-backdrop").classList.toggle("open", open);
        if (open) renderDrawer();
      }

      /* ---------------- Wire Events ---------------- */
      document.getElementById("search-form").addEventListener("submit", function(e) {
        e.preventDefault();
        const q = document.getElementById("bonjourr-search").value;
        const dest = resolveSearchDestination(q);
        if (dest) navigateTo(dest, Boolean(cfg.search.newTab));
      });

      document.getElementById("quick-add-pop").addEventListener("submit", function(e) {
        e.preventDefault();
        const u = document.getElementById("qa-url").value.trim();
        if (!u) return;
        const fixedUrl = u.includes("://") ? u : ("https://" + u);
        cfg.links.items.push({
          title: document.getElementById("qa-title").value.trim() || domainFromUrl(fixedUrl),
          url: fixedUrl,
          icon: document.getElementById("qa-icon").value.trim()
        });
        document.getElementById("qa-title").value = "";
        document.getElementById("qa-url").value = "";
        document.getElementById("qa-icon").value = "";
        document.getElementById("quick-add-pop").classList.add("hidden");
        saveConfig();
        renderLinks();
        if (drawerOpen) renderDrawer();
      });

      document.getElementById("qa-cancel-btn").addEventListener("click", function() {
        document.getElementById("quick-add-pop").classList.add("hidden");
      });

      document.getElementById("notes-textarea").addEventListener("input", function(e) {
        cfg.notes.text = e.target.value;
        saveConfig();
      });
      document.getElementById("notes-mode-btn").addEventListener("click", function() {
        cfg.notes.checklistMode = !cfg.notes.checklistMode;
        saveConfig();
        renderNotes();
      });

      document.querySelectorAll("[data-pomo-mode]").forEach(function(btn) {
        btn.addEventListener("click", function() {
          setPomodoroMode(btn.getAttribute("data-pomo-mode"));
        });
      });
      document.getElementById("pomo-toggle-btn").addEventListener("click", function() {
        if (pomoRunning) {
          pomoRunning = false;
          clearInterval(pomoInterval);
          pomoInterval = null;
        } else {
          pomoRunning = true;
          pomoInterval = setInterval(function() {
            if (pomoRemaining > 0) {
              pomoRemaining -= 1;
              renderPomodoro();
            } else {
              pomoRunning = false;
              clearInterval(pomoInterval);
              pomoInterval = null;
              renderPomodoro();
            }
          }, 1000);
        }
        renderPomodoro();
      });
      document.getElementById("pomo-reset-btn").addEventListener("click", function() {
        setPomodoroMode(pomoMode);
      });

      document.getElementById("settings-fab").addEventListener("click", function() {
        setDrawerOpen(!drawerOpen);
      });
      document.getElementById("drawer-close").addEventListener("click", function() {
        setDrawerOpen(false);
      });
      document.getElementById("drawer-backdrop").addEventListener("click", function() {
        setDrawerOpen(false);
      });
      window.addEventListener("keydown", function(e) {
        if (e.key === "Escape") {
          if (drawerOpen) setDrawerOpen(false);
          document.getElementById("quick-add-pop").classList.add("hidden");
        }
      });
      window.addEventListener("load", function() {
        if (cfg.search.show) document.getElementById("bonjourr-search").focus();
      });

      renderAll();
      setInterval(updateClockAndGreeting, 1000);
    })();
  </script>
</body>
</html>]==]

local html = template
  :gsub("__COLOR_SCHEME__", t.is_dark and "dark" or "light")
  :gsub("__PAGE_BG__", function() return page_bg end)
  :gsub("__FG__", function() return t.foreground end)
  :gsub("__CARD_BG__", function() return card_bg end)
  :gsub("__BORDER__", function() return t.border end)
  :gsub("__ACCENT__", function() return t.accent end)
  :gsub("__SUB__", function() return t.muted_foreground end)
  :gsub("__DEFAULT_LANG__", function() return default_lang end)
  :gsub("__FJOR_DARK__", t.is_dark and "true" or "false")
  :gsub("__SAVED_JSON__", function() return safe_saved_json end)

fjor.register_newtab_html(html)
