<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/coeur-logo-on-dark.svg">
    <img alt="Coeur Browser" src="assets/brand/coeur-logo-on-light.svg" width="280">
  </picture>
</h1>

[![CI](https://github.com/ThomasKleinhans/coeur-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/ThomasKleinhans/coeur-browser/actions/workflows/ci.yml)

A Windows 11 x86-64 browser prototype built with Rust and Chromium Embedded Framework (CEF). It aims for low memory and CPU use, with a native shell for tabs, workspaces, automatic tab sleep and resource use. See the [changelog](CHANGELOG.md), [tab architecture decision](docs/adr/0002-tabs.md), and [automatic sleep decision](docs/adr/0014-automatic-sleep.md).

> [!WARNING]
> **Coeur is missing recent Chrome security fixes, several of them critical.** Coeur uses Chromium 160.0.8195.19 of 9 December 2026, without the fixes Chrome published since. Version 0.4.1 and earlier use Chromium 158 or older, and miss more of them. CEF, the engine Coeur is based on, has no build with all of these fixes yet. Until Coeur updates its engine, visit only sites you trust and do not use it for banking, email or other sensitive accounts.

This is an experimental, unsigned alpha. See the [security review and remaining risks](docs/adr/0015-distribution.md).

## Install, update and remove

1. Get the Windows x64 zip from the [releases page](https://github.com/ThomasKleinhans/coeur-browser/releases). To check it, compare the result of `Get-FileHash <zip>` with the `.sha256` file.
2. Extract the whole folder.
3. Run `install.cmd`, then open Coeur Browser from the Start menu. No administrator rights are needed.

The program is not signed yet, so Windows may show a warning. To use Coeur without installing it, run `coeur_browser.exe` from the extracted folder.

Once installed, Coeur updates itself. Once a day it asks GitHub for a new version, downloads it in the background and installs it when you quit. **Restart to update** in the **⋯** menu does it at once. **Settings > General** shows the state, checks now, or turns this off. Nothing runs while Coeur is closed. See the [decision and its limits](docs/adr/0016-automatic-updates.md).

Version 0.1.0 and copies that run without being installed do not update themselves. For these, close Coeur and run `install.cmd` from the new version. To remove Coeur, use **Settings > Apps > Installed apps** in Windows. Both keep your tabs, favourites and site data. To delete these too, remove the folder `%LOCALAPPDATA%\CoeurBrowser` afterwards.

## Build and run

Install [rustup](https://rustup.rs), which obtains the pinned Rust version, Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK, and PowerShell 7. Use an x64 Developer PowerShell and run from the repository root. The first build needs internet access to crates.io and GitHub.

```powershell
rustup toolchain install
. .\build.ps1
.\target\release\coeur_browser.exe
```

The script obtains the pinned Windows x64 engine from the releases of this repository, verifies its SHA-256 digest, and builds with the Cargo lockfile. It puts the CEF bootstrap with the name and icon of Coeur, `coeur_browser.dll`, the CEF runtime DLLs, resources, locales, and CEF license and credits in `target/release`. Keep the staged files together when moving or comparing builds. Keep a complete copy of the previous staging directory if you need to roll back. The dot-sourced command sets up the import-library path for Cargo commands in the current shell. The build pairs cef-rs `158.1.1+158.0.7` with CEF `160.1.0` and Chromium `160.0.8195.19`. The engine is CEF built with the video and sound decoders of Windows, as described in [`engine`](engine/README.md). You only need to build it yourself to change it. [cef-rs](https://github.com/tauri-apps/cef-rs/tree/6c4b3df07387a600a2dc77e0a8cf2f4c87cdcb46) · [CEF Automated Builds](https://cef-builds.spotifycdn.com/index.html)

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

## Demonstration

1. Launch the release executable. A fresh profile opens `https://example.com/`.
2. Drag the empty part of the top bar to move the window, or double-click it to maximize. Press Ctrl+T to create a tab. Enter `https://www.iana.org/` and press Enter. Follow a link and use Back, Forward, and Reload. Try Stop during a load.
3. Switch tabs with Ctrl+Tab. Close a tab with Ctrl+W and reopen it with Ctrl+Shift+T. When the tabs do not all fit in the sidebar, turn the wheel over the list.
4. Close the window and relaunch with the same profile. The previously selected tab opens automatically. Select another restored tab to load its page. Close every tab until one remains, then close that last tab to exit. Relaunch to restore it.
5. To check pointer and keyboard input, use Tab in a page, scroll, and resize the window. Run the smoke test for a bounded check that the observed browser process tree exits.

| Action | Shortcut |
| --- | --- |
| New tab / New private tab | Ctrl+T / Ctrl+Shift+N |
| Close tab / Reopen closed tab | Ctrl+W / Ctrl+Shift+T |
| Next / Previous tab | Ctrl+Tab / Ctrl+Shift+Tab |
| Move tab up / down | Ctrl+Shift+Page up / Page down |
| Next / Previous workspace | Ctrl+Shift+Right / Ctrl+Shift+Left |
| Edit the address | Ctrl+L |
| Back / Forward | Alt+Left / Alt+Right |
| Reload | Ctrl+R or F5 |
| Find in page | Ctrl+F |
| Zoom in / out / reset | Ctrl+Plus / Ctrl+Minus / Ctrl+0 |
| Add to favourites | Ctrl+D |
| Print | Ctrl+P |
| Search and commands | Ctrl+K |
| Passwords, when the module is on | Ctrl+Shift+L |
| Favourites / History / Downloads | Ctrl+Shift+O / Ctrl+H / Ctrl+J |
| Show or hide the sidebar | Ctrl+Shift+B |
| Settings | Ctrl+comma |

### Search and local data

The address field accepts HTTP and HTTPS URLs, adds HTTPS to recognized bare hosts such as `example.com`, and sends ordinary search terms to DuckDuckGo by default. Suggestions come only from your tabs, favourites and history, so nothing is sent while you type. Choose another search engine in the settings, or give an HTTPS address with one `{query}` placeholder. The chosen engine receives submitted terms. `COEUR_BROWSER_SEARCH` sets that address for one launch.

```powershell
$env:COEUR_BROWSER_SEARCH = 'https://www.google.com/search?q={query}'
.\target\release\coeur_browser.exe
```

The default profile is `%LOCALAPPDATA%\CoeurBrowser`. It holds Chromium's browsing data and the Windows user-protected `tabs.dat` snapshot. The snapshot contains tab IDs, order, titles, full URLs, sleep protection, and the active tab. Windows [DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) protects the snapshot for the current user. Programs running under that account may still read it. Full URLs can include private terms and parameters. This protection applies only to the snapshot. If it cannot be restored, close the browser and move `tabs.dat` to a safe backup before starting fresh. A normal shutdown saves the session. `icons.dat`, protected in the same way, holds small copies of the site icons of the pages listed in the snapshot. The snapshot also holds workspace names and order, pinned tabs, up to 2,000 favourites, up to 160 history entries and up to 32 recently closed tabs. A restart restores URLs and titles, and the reading position of tabs that were asleep. It does not restore back/forward history or form state.

Set `COEUR_BROWSER_PROFILE` to another absolute path for a separate local profile. The QA harness also sets `COEUR_BROWSER_URL` to a loopback start page and supplies a fresh temporary profile.

### Interface

The sidebar holds the navigation buttons, up to four favourites as tiles, the
tabs and the workspaces. Tabs and favourites show the icon of their site, or a
letter when it has none. The tab list scrolls. A tab shows its close button on
hover or when selected, and a middle click closes it. Right-click a tab to pin
it, move it, add it to the favourites, put it to sleep or keep it awake.

A favourite of the sidebar has a page of its own, which is not among the tabs.
Its tile opens it in any workspace, as you left it, and it stays loaded until
you close it. See the [decision](docs/adr/0022-site-icons-and-favourite-pages.md).

The empty parts of the top bar move the window, like a Windows title bar.

The address bar shows the site and the page title. Click it or press Ctrl+L to
edit the full address, with suggestions below. The icon at its left opens the
site panel: connection, permissions and blocked requests. The star at its right
adds the page to the favourites.

The **⋯** button opens the menu, with zoom, find in page, print, favourites,
history, downloads and settings. History, favourites and settings open in place
of the page, which stays loaded behind them. Extensions are not supported.

Coeur can be used from the keyboard. Tab and the arrows move inside a panel,
Escape closes it, and F6 goes from the page to the address bar and the tabs.
Shift+F10 opens the menu of a tab.
**Settings > Shortcuts** lists the keys. Screen readers get the name of every
button and are told what appears. See the
[limits](docs/adr/0018-accessibility.md#limits).

The dark theme is the default. The theme applies to Coeur only, sites keep their
own colours. See the [design decision](docs/adr/0013-interface.md).

### Favourites from another browser

**Import…**, on the favourites page and in **Settings > General**, copies the
favourites of Chrome, Edge, Brave, Vivaldi, Chromium, Opera, Firefox, Zen,
LibreWolf or Waterfox, for the current Windows user. They keep the name of their
folder. Pages you already have are skipped, so you can import again later.
Nothing changes in the other browser. Firefox and the browsers based on it give
their last daily copy, so a favourite added today can be missing. Passwords,
history and cookies are not imported.

### Workspaces and command palette

The sidebar footer shows up to six workspaces as coloured dots. Each one tints
the interface with its colour. Use **+** to create one, and right-click a dot to
change its name, colour or position, or to delete it. A workspace remembers its
selected tab. After a restart, the other tabs load when you select them. All
workspaces share one Chromium profile and its site data.

**Ctrl+K** searches your open tabs, favourites, history and commands.

### Site permissions and browsing data

When a site asks for the camera, microphone, location, notifications or
clipboard, the question appears above the page. **Allow** and **Block** are
remembered for that site. **Not now** refuses once. Screen sharing and every
other request are refused.

The site panel shows the answers for the current site, and **Settings > Privacy**
lists them for every site. **Erase…** there offers two choices: the history with
recently closed tabs, or all browsing data. The second one also signs you out of
sites and removes permissions, cookies and the cache. Quit the browser afterwards
to remove the remaining site data. Open tabs, favourites, workspaces and downloaded files
stay. See the [decision and its limits](docs/adr/0008-site-permissions-and-erasure.md).

### Private tabs

**Ctrl+Shift+N** opens a private tab. Private tabs share cookies and site data
with each other, never with normal tabs. That data stays in memory and goes when
the last private tab closes. They are left out of the history, recently closed
tabs and the saved session. Downloaded files and favourites stay. Sites and your
network can still see what you visit. See the [decision and its limits](docs/adr/0011-private-tabs.md).

### Modules

**Settings > Modules** lists the parts of Coeur you can do without: the ad
blocker, the access for AI assistants and the passwords. A module that is off
does nothing, uses no memory and shows no buttons. Its settings and data stay for
the next time. See the [decision](docs/adr/0020-modules.md).

### Passwords

The password module fills in, saves and shares passwords with a
[Bitwarden](https://bitwarden.com) account, so that you also have them on your
phone and in other browsers. It works with bitwarden.com, bitwarden.eu or a server
of your own. Coeur is not made by Bitwarden.

> [!WARNING]
> Until Coeur updates its engine, try this module with a test account and not with
> your real passwords.

1. Press **Add** beside **Passwords** in **Settings > Modules**, and sign in.
2. Open a site. Coeur fills in the form when exactly one login fits. Otherwise,
   press the key in the top bar, or **Ctrl+Shift+L**, and choose one.
3. After you sign in with a new password, Coeur offers to save it.

**All passwords**, behind the key, opens the full list: search, add, change,
generate, copy, share, and move to the bin. To share, create an organization on
the Bitwarden website and invite the other person, then use **Share…** on an item.
To move from LastPass or another manager, import its file on the Bitwarden website.

The key in the top bar also lists your cards and identities. Choose one to fill in a
payment or an address. Coeur never does this by itself, and leaves alone what you
have typed. The card also goes to the frames of common payment services, such as
Stripe or Adyen, but not to other frames.

While you add a login, **New alias** makes an email address for that site. By
default it adds a tag to your address. **Settings > Modules > Passwords** can use
SimpleLogin, addy.io, Firefox Relay or Fastmail instead, with an account and an API
key of your own.

The vault locks after an hour without use, or when Coeur closes. The same settings
page can replace the master password with a PIN, until Coeur closes, or with Windows
Hello. Private tabs are
never filled in without a click. AI assistants have no access. See the
[decision and its limits](docs/adr/0021-passwords.md#limits).

### Ad and tracker blocking

Requests that match EasyList or EasyPrivacy are blocked. The site panel shows how
many were blocked on the page and can allow ads there, which helps when a site no
longer works. **Settings > Modules** turns blocking off everywhere. Both reload
the page. Ads served by the site itself, and the empty spaces left by blocked ones,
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

- **Put to sleep**, in the menu of a tab, releases the memory of its page. The tab stays in the sidebar. Selecting it reloads the page at the same reading position, with its back and forward history. Save your work first: script state and form edits are lost. If the page shares its process with another tab, its history is lost too. See the [decision and its limits](docs/adr/0006-wake-restoration.md).
- **Automatic sleep** does it for tabs you no longer use, when one of the limits in the settings is reached: 30 minutes without use, 2 GB for all of Coeur, or 12 loaded tabs. It is on by default. Coeur first asks the page whether a reload would lose something. A tab stays loaded when it plays sound or video, is in a call, downloads a file, holds text you typed or unsaved work, or belongs to a site that may send you notifications. The settings change each limit or turn it off. See the [decision and its limits](docs/adr/0014-automatic-sleep.md).
- **Keep awake**, in the menu of a tab, prevents both, and is remembered after a restart. The pages of the sidebar favourites do not sleep by themselves. Pages reached by submitting a form, and pages that are loading, were typed in, use the camera or microphone, or show an error, are never put to sleep.
- A sleeping tab has a faded icon. **Settings > Sleep and memory** shows the memory and processor use of all Coeur processes, the number of loaded and sleeping tabs, and the limits for automatic sleep.

These environment variables replace the limits of the settings for one launch.

| Variable | Effect |
| --- | --- |
| `COEUR_BROWSER_BUDGET_MIB` | Memory of all processes, in MiB. `0` disables this limit. |
| `COEUR_BROWSER_MAX_LIVE` | Number of loaded tabs, those kept awake included. `0` disables this limit. |
| `COEUR_BROWSER_IDLE_SECS` | Idle time of a tab. `0` disables this limit. |
| `COEUR_BROWSER_COOLDOWN_SECS` | Least time between loading or leaving a tab and its sleep. Default 60. |

The policy takes the least recently active eligible tab and closes at most one view at a time. If each background tab is protected or ineligible, the browser can exceed the targets. RAM and CPU are estimates for the observed process tree. Shared processes prevent meaningful per-tab attribution.

### AI assistants

Claude, ChatGPT and other programs that speak the Model Context Protocol can use Coeur by themselves, without a window.

1. Turn on **AI assistants** in **Settings > Modules**. It is off by default, and then nothing runs.
2. Press **Copy** beside your assistant and paste the text where the page says. Claude Code, Claude Desktop, the ChatGPT app and Codex are listed. ChatGPT on the web cannot start a program on your PC.
3. Ask the assistant to use Coeur.

The assistant gets a separate profile that is signed in nowhere. It never sees your tabs, history or accounts. Before it signs in, fills in a password or a card, pays, sends, deletes or downloads something, or opens an address of your local network, Coeur asks you in a Windows dialog. No answer within 45 seconds is a refusal. The icon near the clock shows that an assistant is at work, and stops it at once. Coeur recognizes most sensitive actions, not all of them, and whatever the assistant reads goes to the company that runs it.

While connected, it takes about 7 MB of memory. With a page open, it takes about 140 MB, and that is freed after five minutes without use. See the [decision and its limits](docs/adr/0017-ai-assistants.md).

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
- H.264 video needs a graphics card that decodes it, which is the case of nearly every PC but not of most virtual machines. AAC sound needs the Media Feature Pack on the N editions of Windows. HEVC and protected streaming services do not play. See the [decision and its limits](docs/adr/0023-windows-decoders.md). PDF files open in the browser.
- Chromium remembers the zoom chosen for each site in the profile. Erasing the history keeps it, erasing all browsing data removes it.
- The [compatibility report](docs/compatibility.md) lists what was tested. Hardware acceleration across drivers, IME, screen readers, and mixed-DPI behavior need broader coverage.

## Contributing and releases

Every push to `main` and every pull request is formatted, linted, tested, built and launched once on Windows by [GitHub Actions](.github/workflows/ci.yml). The package is also installed, updated and removed there. Pushing a version tag publishes a release with the Windows zip, its SHA-256 checksum, the file that installed copies read to update themselves, and the changelog section.

See [CONTRIBUTING.md](CONTRIBUTING.md) to propose a change or publish a version, and [security updates](docs/security-updates.md) to keep the engine current. `.\tools\package.ps1` makes the zip and its checksum in `target/package`.

## License

Copyright (C) 2026 Coeur Browser

Coeur Browser is free software: you can redistribute it and/or modify it under the terms of the [GNU General Public License, version 3](LICENSE), as published by the Free Software Foundation. It is distributed without any warranty.

CEF, Chromium and the Rust dependencies keep their own licenses. The filter lists in `assets/filters` come from [EasyList](https://easylist.to/) and are used under GPL-3.0-or-later. The build places the CEF license and the Chromium credits next to the executable.
