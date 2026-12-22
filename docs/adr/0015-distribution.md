# 0015 · Windows package and final review of v0.1.0

## Package

- **One zip, two uses.** `coeur_browser.exe` runs from the extracted folder. `install.cmd` copies it to `%LOCALAPPDATA%\Programs\Coeur Browser` for the current user, adds a Start menu shortcut and an entry in the installed apps. Neither needs administrator rights.
- **A script instead of a setup program.** `tools/setup.ps1` uses the PowerShell included in Windows. A setup program would add a build tool and another unsigned executable. Nothing stays running and there is no scheduled task.
- **`files.sha256` lists every file.** The setup checks all of them before it changes anything. An update is complete beside the old version before it takes its place. Uninstalling removes the listed files only, never something else found in the folder.
- **Browsing data is kept** on update and on uninstall. `setup.ps1 -Uninstall -RemoveData` deletes the default data folder too.
- **The mark that Windows puts on downloaded files is kept**, so Windows can still warn about an unsigned program.

## Same source, same program

The Rust version is pinned in `rust-toolchain.toml`, line endings in `.gitattributes`, and dependencies by the lockfile. The build leaves out the date, the symbol file and the local folders. Two builds in different folders of one PC gave identical `coeur_browser.dll` and `coeur_browser.exe`. Another PC also needs the same Visual Studio tools and Windows SDK, because parts of them are linked into the program. Not compared: a local build with one from GitHub. The zip itself differs, because it holds file dates.

## Moving the window

The top bar was meant to have two empty strips that move the window, but the toolkit gave them a height of zero, so there were none. The whole bar now moves the window, except its controls. Windows handles the move, the double click and snapping, so nothing runs meanwhile. While a panel is open, a click there closes the panel.

## Final review

Same method as the [defensive review](0012-defensive-review.md), on the changes since then and on the package, on 22 December 2026.

| Area | Result |
| --- | --- |
| Sandbox | Restricted renderers and no weakening switch, checked in the installed copy |
| Test interfaces | Absent from the normal build. They need the `tab-smoke` or `resource-bench` feature |
| Program content | No user name or local folder of the PC that built it |
| Setup | Refuses damaged files, paths outside its folder and a running browser. A program of the same Windows account can replace the installed files, as with any per-user install |
| Rust dependencies | 182, no known vulnerability in OSV |
| Engine | **Known vulnerabilities, see below** |

## Remaining risks, most important first

1. **The engine misses three weeks of security fixes.** CEF 158.0.7 holds Chromium 158.0.8127.108. Chrome is at 159.0.8154.113, and its updates of 8, 15 and 17 December fixed hundreds of defects, several of them critical. CEF has no build of Chrome 159. Its newest build of the older branch, 156.0.35, has only part of these fixes, and an older engine may not read existing data. The next step is CEF 160 as soon as it is stable. Until then, visit only sites you trust and sign in to nothing important.
2. **No automatic update.** Someone has to follow the [procedure](../security-updates.md) and hand over each new version. *Since v0.1.1, installed copies [update themselves](0016-automatic-updates.md).*
3. **Not signed.** Windows warns at first launch, and nobody can verify who made the program except with the checksum.
4. **No Safe Browsing and no update of revoked certificates**, as in 0012.
5. **Two old defects without a known cause.** A reload that got no answer and a crashed page that stayed closed. They were not seen again. A second attempt after three seconds is only a safeguard.
6. **One PC.** Not tested on a new Windows, on other graphics hardware, with a screen reader or with a real camera.
7. **No review by an independent person.** Required before sensitive use.
