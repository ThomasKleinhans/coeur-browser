# Rust Browser 0.0.1

A Windows 11 x86-64 browser proof of concept built with Rust and Chromium Embedded Framework (CEF). The application hosts one browser view with Chromium's native address bar, Back, Forward, and Reload.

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

1. Launch the release executable and wait for `https://example.com/` to render.
2. Click the address bar, enter `https://www.iana.org/`, and press Enter. Click a link in the page and use Back, Forward, and Reload. Check that the address follows navigation.
3. Use Tab in the page, scroll by keyboard and mouse, and drag the window edge. Check that the page reflows and that pointer input still lands where expected.
4. Close the window while a page is loading. Run the smoke test for a bounded check that the observed browser process tree exits.

The normal profile lives in `%LOCALAPPDATA%\RustBrowser`. The QA harness supplies an absolute temporary profile path and a loopback start page through environment variables.

```powershell
$exe = (Resolve-Path .\target\release\rust_browser.exe).Path
pwsh -NoProfile -File .\qa\browser-check.ps1 -Exe $exe -Mode Smoke
pwsh -NoProfile -File .\qa\browser-check.ps1 -Exe $exe -Mode Benchmark -Runs 3
```

The benchmark starts a fresh profile for each loopback fixture run. It records process-tree private memory in MiB, CPU as a percentage of one logical core, observed process counts, and readiness and shutdown times. Record the OS build, GPU and driver, power mode, display scale, and window dimensions with the results. Private bytes measure committed private memory. See the [benchmark protocol](qa/README.md) for the settle period, sampling, and measurement limits.

## Architecture

| Approach | Decision and trade-off |
| --- | --- |
| Windowed CEF Views | Adopted. CEF owns the native window, Chromium toolbar, browser compositor, and input routing. This keeps the Rust application small and gives it a baseline for measuring the CEF process tree. Custom chrome is limited to the controls exposed by Views. [CEF example](https://github.com/chromiumembedded/cef/blob/master/tests/cefsimple/simple_app.cc) |
| GPU-accelerated off-screen rendering | Deferred. It lets the host compose web content alongside its own UI. On Windows, CEF supplies a shared texture handle for the duration of a paint callback. The host must manage transfers to its own textures, presentation, input, and resize and DPI changes. GPU sharing can avoid CPU readback, while texture copies and extra surfaces still carry a cost. [CEF render handler](https://github.com/chromiumembedded/cef/blob/master/include/cef_render_handler.h) |
| GPUI | A GPU-rendered Rust UI candidate for future custom chrome. Hosting a windowed CEF child would require checking native window ownership, event-loop integration, focus, and DPI behavior. Off-screen rendering would require a texture bridge into the GPUI renderer. [GPUI](https://gpui.rs/) |
| egui / eframe | A native Rust option with `wgpu` and `glow` renderers. The `wgpu` route is a candidate for cef-rs accelerated texture import. The integration would still need frame scheduling, input and accessibility, and a tested graphics-backend match on Windows. [eframe renderers](https://docs.rs/eframe/latest/eframe/enum.Renderer.html) · [cef-rs texture import](https://github.com/tauri-apps/cef-rs/tree/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46/cef/src/osr_texture_import) |

The Cargo configuration links directly to the C API in libcef.lib via the cef-rs bindings. It overrides the cef-dll-sys native build script on Windows x64, so build.ps1 owns runtime staging and SDK verification. This avoids compiling the unused C++ wrapper. Update the crate, SDK URL, hash, and bootstrap together.

The Windows entry point uses CEF's matching sandbox-enabled bootstrap executable for both the browser and child processes. The bootstrap owns the sandbox information and passes it to the Rust DLL. Rust dispatches subprocess roles before creating UI. The browser process initializes CEF on the main thread and quits its message loop after browser closure, then shuts down CEF. The Windows bootstrap and staging are platform-specific. CEF Views is available for future platform ports. [CEF sandbox setup](https://chromiumembedded.github.io/cef/sandbox_setup) · [cef-rs Windows example](https://github.com/tauri-apps/cef-rs/blob/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46/examples/cefsimple/src/win.rs)

## Scope and next milestone

- The supported target is Windows 11 x86-64. The prototype centers on one browser view. Multi-window behavior, custom permission and download UX, extensions, workspaces, profile management, and synchronization are outside this milestone.
- The loopback fixture establishes one reproducible baseline. Web compatibility, hardware acceleration across drivers, IME, accessibility, and mixed-DPI behavior each need broader coverage.
- Next, automate an interactive Windows release smoke test, verify sandbox and process roles on supported machines, and establish idle and active-page baselines. Revisit custom chrome or off-screen rendering when a concrete UI requirement warrants the additional host integration.

## Validation on Windows 11 build 26300

The release build rendered Example Domain and IANA. Address entry, Enter, Back, Forward, Reload and maximized layout were exercised. Closing during a pending loopback response returned 0. An invalid fixture URL returned 1. No prototype processes remained. See the [measured baseline](qa/README.md#001-reference-run).

The native toolbar also exposes Chromium menu and profile controls. Page-requested popups are blocked. Click the address field to edit it. Keyboard-only focus transfer, manual edge dragging, IME and mixed-DPI behavior require more testing. The sampled browser, renderer, GPU and utility processes had no sandbox-disabling switch. Process tokens and the forced toolbar-failure path were not independently tested. This is an unsigned development build.

The reference machine used a temporary Rust installation under target, rust-lld and extracted MSVC and Windows SDK libraries. The SDK extractor could not create a versioned include symlink. The direct C API build succeeded with the extracted libraries. Use the standard prerequisites above on a fresh machine. Deleting target on the reference machine also removes its temporary toolchain.
