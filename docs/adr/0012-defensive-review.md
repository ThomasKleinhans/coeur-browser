# 0012 · Defensive review of v0.0.6

Continued in the [final review of v0.1.0](0015-distribution.md).

A review of what a page, a file or a stolen profile could obtain, and of what the browser sends on its own.

## Fixed during the review

- Chromium contacted Google at each start, without any page asking: component and model downloads, clock, AI search availability. These are off. `qa/network-check.py` lists every request made beside an open page and finds none, except tests of the DNS servers set in Windows when they offer encryption.
- Chromium kept its own list of visited addresses, in `History`, `Top Sites` and `segmentation_platform`. **Erase history** did not reach them, and **Erase browsing data** missed the last one. They are no longer written, and **Erase browsing data** removes what earlier versions left. Use it once after updating.
- Password saving and form filling are turned off in Chromium too, not only absent from the interface.

## In place

| Area | State |
| --- | --- |
| Sandbox | Chromium's, through the CEF bootstrap. `qa/sandbox.ps1` checks renderer tokens and switches |
| Privileged interfaces | No script bindings, no remote debugging port. Command-line switches are ignored. A start address from the environment must be loopback |
| Addresses | HTTP and HTTPS only in tabs. Links to other programs are refused, in frames too. Pop-ups become tabs or are blocked, without access to the opener |
| Permissions | Asked each time or stored per site. Everything unknown is refused, screen capture included |
| Downloads | The user picks the destination. Windows marks the file as coming from the web. The browser never opens it |
| Session file | Protected for the Windows account. Written to a new file, then renamed |
| Private tabs | In memory only, see [0011](0011-private-tabs.md) |
| Dependencies | Versions and checksums are locked. The CEF archive is checked against a pinned SHA-256. The 182 crates had no known vulnerability in [OSV](https://osv.dev) on 22 December 2026 |
| Engine | CEF 158.0.7 was the latest build of the newest stable branch on that date |

## Remaining risks

- There is no automatic update. An old copy keeps the vulnerabilities of its Chromium version. This is the main reason not to use this version for sensitive accounts.
- Without component updates, revoked certificates and similar lists stay as they were when CEF was built. Chromium's Safe Browsing warnings are not available either.
- The program is not signed.
- A program running under the same Windows account can read cookies, site data and the session file.
- Another program can start the browser with a different profile folder or search address through environment variables.
- A page can open the print dialog repeatedly.
- The names of the features turned off can change with Chromium. Run the network and private tab checks after each CEF update.
- Camera and microphone questions were tested without a device answering.
