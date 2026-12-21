# Changelog

## 0.0.5

- Added a burgundy dark shell based on the supplied mockup, a compact sidebar and workspace indicators.
- Added persistent workspaces, tab movement, ordering, pinning and reopen across restarts.
- Added favourites, bounded browsing history and a native search and command palette.
- Deferred split view and peek. Unavailable controls remain visible and disabled.

## 0.0.4

- Fixed initial Windows window placement and browser viewport layout to address the blank page at startup on mixed-DPI displays.

- Added a native vertical tab sidebar, connection scheme and tab-state indicators, and a compact settings panel.
- Added light and dark browser chrome with a theme preference stored in the protected session.
- Added a reproducible 50-tab mixed workload for release performance checks.

## 0.0.3

- Verified the Windows release against Zen, Firefox and Chrome in [51 measured runs](benchmarks/results/2026-12-19-810e817/report.md). At 50 tabs, discarding 49 eligible views reduced private commit by 81.35% relative to keeping the same views loaded.

- Added explicit per-page auto sleep consent, manual sleep, and persisted per-tab protection. Sleeping tabs remain selectable and reload their retained URL on demand.
- Added least-recently-used eviction under configurable private commit, live-view, and idle thresholds, with a cooldown and conservative eligibility checks.
- Added a native resource row with observed process-tree private commit and CPU, live and sleeping views, and the most recent sleep reason.
- Added an opt-in release benchmark for fully loaded and managed loopback workloads and a shared process-tree comparator for Rust Browser, Zen, Firefox, and Chrome.

## 0.0.2

- Added native tab controls, selection and cycling, close and reopen, and keyboard shortcuts.
- Added Windows DPAPI-protected session snapshots with automatic active-tab restore and on-demand creation of the other views.
- Replaced the prototype's Chromium toolbar with native Views controls for URL entry, configurable HTTPS search, navigation, and load status.
- Added top-level HTTP(S) validation, conversion of eligible user-initiated links to tabs, and status messages for blocked pop-ups, disabled downloads, load errors, and renderer termination.
- Added a renderer-token probe and a release-only integration procedure for history, three ten-tab cycles, restart and last-tab exit.

## 0.0.1

- Established the native Windows x64 proof of concept with the CEF bootstrap, sandboxed process setup, windowed web rendering, and basic Chromium navigation controls.
- Added the release staging script, loopback smoke test, and process-tree benchmark. See the [reference run](qa/README.md#001-reference-run).
