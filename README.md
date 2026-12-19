# Rust Browser 0.0.2

A Windows 11 x86-64 browser prototype built with Rust and Chromium Embedded Framework (CEF). Its native controls provide tabs, an address and search field, and Back, Forward, and Reload or Stop. See the [changelog](CHANGELOG.md) and [tab architecture decision](docs/adr/0002-tabs.md).

## Build and run

Install stable Rust with the `x86_64-pc-windows-msvc` toolchain, Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK, and PowerShell 7. Use an x64 Developer PowerShell and run from the repository root. The first build needs internet access to crates.io and the CEF Automated Builds CDN.

```powershell
rustup component add rustfmt clippy
. .\build.ps1
.\target\release\rust_browser.exe
```

The script obtains the pinned Windows x64 CEF SDK, verifies its SHA-256 digest, and builds with the Cargo lockfile. It puts the renamed CEF bootstrap, `rust_browser.dll`, the CEF runtime DLLs, resources, locales, and CEF license and credits in `target/release`. Keep the staged files together when moving or comparing builds. Keep a complete copy of the previous staging directory if you need to roll back. The dot-sourced command sets up the import-library path for Cargo commands in the current shell. The build pairs cef-rs `158.1.1+158.0.7` with CEF `158.0.7` and Chromium `158.0.8127.108`. [cef-rs](https://github.com/tauri-apps/cef-rs/tree/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46) · [CEF Automated Builds](https://cef-builds.spotifycdn.com/index.html)

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

## Demonstration

1. Launch the release executable. A fresh profile opens `https://example.com/`.
2. Press Ctrl+T to create a tab. Enter `https://www.iana.org/` and press Enter. Follow a link and use Back, Forward, and Reload. Try Stop during a load.
3. Switch tabs with Ctrl+Tab. Close a tab with Ctrl+W and reopen it with Ctrl+Shift+T. With more than five tabs, use the arrows at either end of the tab row to move between groups of five.
4. Close the window and relaunch with the same profile. The previously selected tab opens automatically. Select another restored tab to load its page. Close every tab until one remains, then close that last tab to exit. Relaunch to restore it.
5. To check pointer and keyboard input, use Tab in a page, scroll, and resize the window. Run the smoke test for a bounded check that the observed browser process tree exits.

| Action | Shortcut |
| --- | --- |
| Focus and select the address | Ctrl+L |
| New tab / Close current tab | Ctrl+T / Ctrl+W |
| Reopen the most recently closed tab | Ctrl+Shift+T |
| Next / Previous tab | Ctrl+Tab / Ctrl+Shift+Tab |
| Back / Forward | Alt+Left / Alt+Right |
| Reload | Ctrl+R or F5 |

### Search and local data

The address field accepts HTTP and HTTPS URLs, adds HTTPS to recognized bare hosts such as `example.com`, and sends ordinary search terms to DuckDuckGo by default. Change the provider in the launch shell by setting `RUST_BROWSER_SEARCH` to an HTTPS URL with exactly one `{query}` placeholder in its query string. The application URL-encodes the term before substitution. The configured provider receives submitted terms.

```powershell
$env:RUST_BROWSER_SEARCH = 'https://www.google.com/search?q={query}'
.\target\release\rust_browser.exe
```

The default profile is `%LOCALAPPDATA%\RustBrowser`. It holds Chromium's browsing data and the Windows user-protected `tabs.dat` snapshot. The snapshot contains tab IDs, order, titles, full URLs, and the active tab. Windows [DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) protects the snapshot for the current user. Programs running under that account may still read it. Full URLs can include private terms and parameters. This protection applies only to the snapshot. If it cannot be restored, close the browser and move `tabs.dat` to a safe backup before starting fresh. A normal shutdown saves the session. Recently closed tabs are held in memory for the current run. A restart restores URLs and titles, with no browser back/forward history or form state restored by the tab model.

Set `RUST_BROWSER_PROFILE` to another absolute path for a separate local profile. The QA harness also sets `RUST_BROWSER_URL` to a loopback start page and supplies a fresh temporary profile.

### Smoke test and benchmark

See [v0.0.2 validation](qa/v0.0.2.md) for the automated two-launch tab test, sandbox check and measured results.

```powershell
$exe = (Resolve-Path .\target\release\rust_browser.exe).Path
pwsh -NoProfile -File .\qa\browser-check.ps1 -Exe $exe -Mode Smoke
pwsh -NoProfile -File .\qa\browser-check.ps1 -Exe $exe -Mode Benchmark -Runs 3
```

The benchmark starts a fresh profile for each loopback fixture run. It records process-tree private memory in MiB, CPU as a percentage of one logical core, observed process counts, and readiness and shutdown times. Record the OS build, GPU and driver, power mode, display scale, and window dimensions with the results. Private bytes measure committed private memory. See the [benchmark protocol](qa/README.md) for the settle period, sampling, and measurement limits.

## Architecture

| Approach | Decision and trade-off |
| --- | --- |
| Windowed CEF Views | Adopted. CEF owns the native window, browser compositor, and input routing. Rust builds the tab strip and navigation controls with CEF's native Views widgets. Custom chrome is limited to the controls exposed by Views. [CEF example](https://github.com/chromiumembedded/cef/blob/master/tests/cefsimple/simple_app.cc) |
| GPU-accelerated off-screen rendering | Deferred. It lets the host compose web content alongside its own UI. On Windows, CEF supplies a shared texture handle for the duration of a paint callback. The host must manage transfers to its own textures, presentation, input, and resize and DPI changes. GPU sharing can avoid CPU readback, while texture copies and extra surfaces still carry a cost. [CEF render handler](https://github.com/chromiumembedded/cef/blob/master/include/cef_render_handler.h) |
| GPUI | A GPU-rendered Rust UI candidate for future custom chrome. Hosting a windowed CEF child would require checking native window ownership, event-loop integration, focus, and DPI behavior. Off-screen rendering would require a texture bridge into the GPUI renderer. [GPUI](https://gpui.rs/) |
| egui / eframe | A native Rust option with `wgpu` and `glow` renderers. The `wgpu` route is a candidate for cef-rs accelerated texture import. The integration would still need frame scheduling, input and accessibility, and a tested graphics-backend match on Windows. [eframe renderers](https://docs.rs/eframe/latest/eframe/enum.Renderer.html) · [cef-rs texture import](https://github.com/tauri-apps/cef-rs/tree/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46/cef/src/osr_texture_import) |

The Cargo configuration links directly to the C API in libcef.lib via the cef-rs bindings. It overrides the cef-dll-sys native build script on Windows x64, so build.ps1 owns runtime staging and SDK verification. This avoids compiling the unused C++ wrapper. Update the crate, SDK URL, hash, and bootstrap together.

The Windows entry point uses CEF's matching sandbox-enabled bootstrap executable for both the browser and child processes. The bootstrap owns the sandbox information and passes it to the Rust DLL. Rust dispatches subprocess roles before creating UI. The browser process initializes CEF on the main thread and quits its message loop after browser closure, then shuts down CEF. The Windows bootstrap and staging are platform-specific. CEF Views is available for future platform ports. [CEF sandbox setup](https://chromiumembedded.github.io/cef/sandbox_setup) · [cef-rs Windows example](https://github.com/tauri-apps/cef-rs/blob/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46/examples/cefsimple/src/win.rs)

## Scope and next milestone

- The supported target is Windows 11 x86-64. The prototype has one window. User-initiated HTTP(S) links that request a supported tab disposition can open a new tab. Other pop-ups are blocked. Downloads are disabled and show a status message.
- Restored background tabs initially use only session metadata. After selection, views remain live when hidden. Automatic hibernation, multi-window support, extensions, workspaces, private browsing mode, and synchronization are outside this milestone.
- The loopback fixture establishes one reproducible baseline. Web compatibility, hardware acceleration across drivers, IME, accessibility, and mixed-DPI behavior each need broader coverage.
- Next, automate an interactive Windows release smoke test, verify sandbox and process roles on supported machines, and establish idle and active-page baselines. Revisit custom chrome or off-screen rendering when a concrete UI requirement warrants the additional host integration.

## 0.0.1 reference validation on Windows 11 build 26300

The release build rendered Example Domain and IANA. Address entry, Enter, Back, Forward, Reload and maximized layout were exercised. Closing during a pending loopback response returned 0. An invalid fixture URL returned 1. No prototype processes remained. See the [measured baseline](qa/README.md#001-reference-run).

The native toolbar also exposes Chromium menu and profile controls. Page-requested popups are blocked. Click the address field to edit it. Keyboard-only focus transfer, manual edge dragging, IME and mixed-DPI behavior require more testing. The sampled browser, renderer, GPU and utility processes had no sandbox-disabling switch. Subsequent checks confirmed restricted renderer tokens. The forced toolbar-failure path was not tested. This is an unsigned development build.

The reference machine used a temporary Rust installation under target, rust-lld and extracted MSVC and Windows SDK libraries. The SDK extractor could not create a versioned include symlink. The direct C API build succeeded with the extracted libraries. Use the standard prerequisites above on a fresh machine. Deleting target on the reference machine also removes its temporary toolchain.
