# Coeur Browser

[![CI](https://github.com/ThomasKleinhans/coeur-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/ThomasKleinhans/coeur-browser/actions/workflows/ci.yml)

A Windows 11 x86-64 browser prototype built with Rust and Chromium Embedded Framework (CEF). It aims for low memory and CPU use, with a native shell for tabs, workspaces, optional tab sleep and resource use. See the [changelog](CHANGELOG.md), [tab architecture decision](docs/adr/0002-tabs.md), and [resource manager decision](docs/adr/0003-resources.md).

This is an early, unsigned development build without automatic updates. Do not use it for sensitive accounts. See the [security review](docs/adr/0012-defensive-review.md).

## Download

Get the Windows x64 zip from the [releases page](https://github.com/ThomasKleinhans/coeur-browser/releases), extract the whole folder and run `coeur_browser.exe`. The program is not signed yet, so Windows may show a warning at first launch.

## Build and run

Install stable Rust with the `x86_64-pc-windows-msvc` toolchain, Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK, and PowerShell 7. Use an x64 Developer PowerShell and run from the repository root. The first build needs internet access to crates.io and the CEF Automated Builds CDN.

```powershell
rustup component add rustfmt clippy
. .\build.ps1
.\target\release\coeur_browser.exe
```

The script obtains the pinned Windows x64 CEF SDK, verifies its SHA-256 digest, and builds with the Cargo lockfile. It puts the renamed CEF bootstrap, `coeur_browser.dll`, the CEF runtime DLLs, resources, locales, and CEF license and credits in `target/release`. Keep the staged files together when moving or comparing builds. Keep a complete copy of the previous staging directory if you need to roll back. The dot-sourced command sets up the import-library path for Cargo commands in the current shell. The build pairs cef-rs `158.1.1+158.0.7` with CEF `158.0.7` and Chromium `158.0.8127.108`. [cef-rs](https://github.com/tauri-apps/cef-rs/tree/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46) · [CEF Automated Builds](https://cef-builds.spotifycdn.com/index.html)

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

## Demonstration

1. Launch the release executable. A fresh profile opens `https://example.com/`.
2. Press Ctrl+T to create a tab. Enter `https://www.iana.org/` and press Enter. Follow a link and use Back, Forward, and Reload. Try Stop during a load.
3. Switch tabs with Ctrl+Tab. Close a tab with Ctrl+W and reopen it with Ctrl+Shift+T. When the tabs do not all fit in the sidebar, use **Previous** and **Next**.
4. Close the window and relaunch with the same profile. The previously selected tab opens automatically. Select another restored tab to load its page. Close every tab until one remains, then close that last tab to exit. Relaunch to restore it.
5. To check pointer and keyboard input, use Tab in a page, scroll, and resize the window. Run the smoke test for a bounded check that the observed browser process tree exits.

| Action | Shortcut |
| --- | --- |
| Focus and select the address | Ctrl+L |
| New tab / Close current tab | Ctrl+T / Ctrl+W |
| Reopen the most recently closed tab | Ctrl+Shift+T |
| New private tab | Ctrl+Shift+N |
| Next / Previous tab | Ctrl+Tab / Ctrl+Shift+Tab |
| Back / Forward | Alt+Left / Alt+Right |
| Reload | Ctrl+R or F5 |
| Downloads | Ctrl+J |
| Print | Ctrl+P |

### Search and local data

The address field accepts HTTP and HTTPS URLs, adds HTTPS to recognized bare hosts such as `example.com`, and sends ordinary search terms to DuckDuckGo by default. Change the provider in the launch shell by setting `COEUR_BROWSER_SEARCH` to an HTTPS URL with exactly one `{query}` placeholder in its query string. The application URL-encodes the term before substitution. The configured provider receives submitted terms.

```powershell
$env:COEUR_BROWSER_SEARCH = 'https://www.google.com/search?q={query}'
.\target\release\coeur_browser.exe
```

The default profile is `%LOCALAPPDATA%\CoeurBrowser`. It holds Chromium's browsing data and the Windows user-protected `tabs.dat` snapshot. The snapshot contains tab IDs, order, titles, full URLs, sleep protection, and the active tab. Windows [DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) protects the snapshot for the current user. Programs running under that account may still read it. Full URLs can include private terms and parameters. This protection applies only to the snapshot. If it cannot be restored, close the browser and move `tabs.dat` to a safe backup before starting fresh. A normal shutdown saves the session. The snapshot also holds workspace names and order, pinned tabs, favourites, up to 160 history entries and up to 32 recently closed tabs. A restart restores URLs and titles, and the reading position of tabs that were asleep. It does not restore back/forward history or form state.

Set `COEUR_BROWSER_PROFILE` to another absolute path for a separate local profile. The QA harness also sets `COEUR_BROWSER_URL` to a loopback start page and supplies a fresh temporary profile.

### Native shell

The sidebar holds the navigation buttons, up to four recent favourites as
tiles, the vertical tabs and the workspaces. When the tabs do not all fit,
**Previous** and **Next** show the adjacent page. A tab shows its close
button on hover or when selected. Keyboard focus reaches the native buttons
via Tab, and Ctrl+Tab cycles through all tabs.

The address bar shows the site and the page title. Click it or press Ctrl+L to
edit the full URL. Escape restores the URL, then returns to the page. A padlock
marks HTTPS and a globe marks other schemes. The icon is descriptive.
Certificate failures appear in the page status and Chromium keeps control of
certificate validation.

The star adds the page to the favourites. The puzzle button opens a menu with
the command palette, favourites, history, theme and settings. Extensions are
not supported, and the menu says so. Settings also open with Ctrl+comma. The
shell starts in the dark theme and stores the chosen theme in the protected
session on normal exit. Web content keeps its own appearance.

See the [design decision](docs/adr/0004-native-shell.md).

### Workspaces and command palette

The sidebar footer shows up to six coloured workspace dots. Each workspace
tints the whole shell with its colour. Use **+** to create a workspace and **Ctrl+Shift+Left/Right**
to switch. The bar lists the selected workspace's tabs. A workspace remembers
its selected tab. When reopening the app, the other tabs load on demand.
All workspaces share one Chromium profile and its site data.

- **Ctrl+K** opens the command palette with search across open tabs,
  favourites and history. Use the visible controls to move the active tab
  to the next workspace, pin it, reorder it or reorder the active workspace.
- Select **Rename** and type the name after the suggested prefix, then press
  Enter. **Ctrl+Shift+T** reopens the most recently closed tab in its workspace.
- **Ctrl+D** toggles the current page in favourites. Search with `favourites:`
  or `history:` to show only that section. **Ctrl+Shift+B** toggles the sidebar.

### Site permissions and browsing data

When a site asks for the camera, microphone, location, notifications or
clipboard, the question appears above the page. **Allow** and **Block** are
remembered for that site. **Not now** refuses once. Screen sharing and every
other request are refused.

The settings (**Ctrl+comma**) show the answers for the current site and
**Reset site permissions**. **Erase history** clears visited pages and recently
closed tabs. **Erase browsing data** also signs you out of sites and removes
permissions, cookies and the cache. Quit the browser afterwards to remove the
remaining site data. Open tabs, favourites, workspaces and downloaded files
stay. See the [decision and its limits](docs/adr/0008-site-permissions-and-erasure.md).

### Private tabs

**Ctrl+Shift+N** opens a private tab. Private tabs share cookies and site data
with each other, never with normal tabs. That data stays in memory and goes when
the last private tab closes. They are left out of the history, recently closed
tabs and the saved session. Downloaded files and favourites stay. Sites and your
network can still see what you visit. See the [decision and its limits](docs/adr/0011-private-tabs.md).

### Ad and tracker blocking

Requests that match EasyList or EasyPrivacy are blocked. The settings show how
many were blocked on the page. **Allow ads on this site** helps when a site no
longer works, and **Turn ad blocking off** applies everywhere. Both reload the
page. Ads served by the site itself, and the empty spaces left by blocked ones,
can remain. The lists come with each version and are never downloaded by the
browser. See the [decision and its limits](docs/adr/0009-content-blocking.md).

### Downloads

Windows asks for a name and a folder before each file is saved. The arrow at the
bottom of the sidebar, or **Ctrl+J**, shows the downloads since the browser
started, with their progress and any error. Cancel a transfer there, or show a
finished file in its folder. The browser never opens a file itself. Closing a tab
or the window during a download asks you to close it again, which cancels the
transfer. Pause and resume are not available. See the [decision](docs/adr/0007-downloads.md).

### Tab sleep and resource use

- **Allow auto sleep** then **Confirm auto sleep** permits one discard of the selected page after you switch away. Choose **Revoke auto sleep** to withdraw permission while the page is selected. Navigating, reactivating the page, or interacting with content revokes consent. The policy leaves unapproved pages live.
- **Sleep tab** then **Confirm sleep** switches to another tab and releases the memory of the selected page. At least two tabs are required. The tab stays in the sidebar. Selecting it reloads the page at the same reading position, with its back and forward history. Save your work first: script state and form edits are lost. If the page shares its process with another tab, its history is lost too. See the [decision and its limits](docs/adr/0006-wake-restoration.md).
- **Protect tab** prevents both automatic and manual sleep. This preference survives normal shutdown. The browser also excludes pages reached by submitting a form and pages that are loading, have observed interaction or capture, or display a page error. CEF can report capture, while the app relies on explicit consent and tab protection for cases such as playback, picture-in-picture, and script-managed drafts.
- A page that is not in memory has a faded badge in the sidebar. Accessible names also announce loading, errors, sleep and protection. The resource row shows process-tree private commit, CPU as a percentage of one logical core, observed process count, live and asleep counts, and the most recent sleep reason.

Set these environment variables in the launch shell to tune automatic sleep. Restart the browser to apply changes.

| Variable | Default | Effect |
| --- | ---: | --- |
| `COEUR_BROWSER_BUDGET_MIB` | 2048 | Soft process-tree private commit threshold in MiB. `0` disables pressure from this threshold. |
| `COEUR_BROWSER_MAX_LIVE` | 12 | Soft live view threshold, including protected views. `0` disables this trigger. |
| `COEUR_BROWSER_IDLE_SECS` | 1800 | Maximum eligible idle time before an idle-triggered sleep. `0` disables this trigger. |
| `COEUR_BROWSER_COOLDOWN_SECS` | 60 | Minimum age of the live view and minimum time since it moved to the background. The minimum accepted effective value is one second. |

The policy takes the least recently active eligible tab and closes at most one view at a time. If each background tab is protected or ineligible, the browser can exceed the targets. RAM and CPU are estimates for the observed process tree. Shared processes prevent meaningful per-tab attribution.

### Smoke test and benchmarks

See the [Windows checks](qa/README.md) and the [benchmarks](benchmarks/README.md).

## Architecture

| Approach | Decision and trade-off |
| --- | --- |
| Windowed CEF Views | Adopted. CEF owns the native window, browser compositor, and input routing. Rust builds the tab strip and navigation controls with CEF's native Views widgets. Custom chrome is limited to the controls exposed by Views. [CEF example](https://github.com/chromiumembedded/cef/blob/master/tests/cefsimple/simple_app.cc) |
| GPU-accelerated off-screen rendering | Deferred. It lets the host compose web content alongside its own UI. On Windows, CEF supplies a shared texture handle for the duration of a paint callback. The host must manage transfers to its own textures, presentation, input, and resize and DPI changes. GPU sharing can avoid CPU readback, while texture copies and extra surfaces still carry a cost. [CEF render handler](https://github.com/chromiumembedded/cef/blob/master/include/cef_render_handler.h) |
| GPUI | A GPU-rendered Rust UI candidate for future custom chrome. Hosting a windowed CEF child would require checking native window ownership, event-loop integration, focus, and DPI behavior. Off-screen rendering would require a texture bridge into the GPUI renderer. [GPUI](https://gpui.rs/) |
| egui / eframe | A native Rust option with `wgpu` and `glow` renderers. The `wgpu` route is a candidate for cef-rs accelerated texture import. The integration would still need frame scheduling, input and accessibility, and a tested graphics-backend match on Windows. [eframe renderers](https://docs.rs/eframe/latest/eframe/enum.Renderer.html) · [cef-rs texture import](https://github.com/tauri-apps/cef-rs/tree/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46/cef/src/osr_texture_import) |

The Cargo configuration links directly to the C API in libcef.lib via the cef-rs bindings. It overrides the cef-dll-sys native build script on Windows x64, so build.ps1 owns runtime staging and SDK verification. This avoids compiling the unused C++ wrapper. Update the crate, SDK URL, hash, and bootstrap together.

The Windows entry point uses CEF's matching sandbox-enabled bootstrap executable for both the browser and child processes. The bootstrap owns the sandbox information and passes it to the Rust DLL. Rust dispatches subprocess roles before creating UI. The browser process initializes CEF on the main thread and quits its message loop after browser closure, then shuts down CEF. The Windows bootstrap and staging are platform-specific. CEF Views is available for future platform ports. [CEF sandbox setup](https://chromiumembedded.github.io/cef/sandbox_setup) · [cef-rs Windows example](https://github.com/tauri-apps/cef-rs/blob/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46/examples/cefsimple/src/win.rs)

## Scope and limitations

- The supported target is Windows 11 x86-64. The prototype has one window. User-initiated HTTP(S) links that request a supported tab disposition can open a new tab. Other pop-ups and links to other programs are blocked.
- Restored background tabs initially use only session metadata. A live background view keeps its Chromium state until closed or discarded. This release implements discard and reload. Multi-window support, extensions, and synchronization are not available.
- Videos and calls that need H.264, HEVC or AAC, and protected streaming services, do not play. PDF files open in the browser. See the [details](docs/adr/0010-documents-and-media.md).
- Web compatibility, hardware acceleration across drivers, IME, accessibility, and mixed-DPI behavior need broader coverage.

## Contributing and releases

Every push to `main` and every pull request is formatted, linted, tested, built and launched once on Windows by [GitHub Actions](.github/workflows/ci.yml). Pushing a version tag publishes a release with the Windows zip, its SHA-256 checksum and the changelog section.

See [CONTRIBUTING.md](CONTRIBUTING.md) to propose a change or publish a version.

## License

Copyright (C) 2026 Coeur Browser

Coeur Browser is free software: you can redistribute it and/or modify it under the terms of the [GNU General Public License, version 3](LICENSE), as published by the Free Software Foundation. It is distributed without any warranty.

CEF, Chromium and the Rust dependencies keep their own licenses. The filter lists in `assets/filters` come from [EasyList](https://easylist.to/) and are used under GPL-3.0-or-later. The build places the CEF license and the Chromium credits next to the executable.
