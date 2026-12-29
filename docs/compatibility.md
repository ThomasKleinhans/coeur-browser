# Compatibility report

State of the version after 0.4.1, with Chromium 160, on one Windows 11 PC on 29 December 2026. "Not tested" does not mean that it works.

## Web features

`python qa/compatibility-check.py --exe $exe` runs a local page that uses each feature, not only looks for its name.

| Area | Result |
| --- | --- |
| Modern CSS, web components, dialogs, popovers, animations | Works |
| Form values, validation and submission | Works |
| Single-page navigation, streaming requests, server-sent events | Works |
| Local storage, cookies, IndexedDB, workers, service workers | Works |
| WebAssembly, Canvas, WebGL 2, WebGPU, Web Audio | Works |
| Data connection between two pages (WebRTC) | Works |
| VP9, AV1 and Opus media | Works |
| H.264 and AAC media | Works with the decoders of Windows and of the graphics card, see [0023](adr/0023-windows-decoders.md) |
| HEVC media | Not supported |
| Protected streaming (Widevine) | Not supported |

## Recovery

| Case | Result |
| --- | --- |
| The process of a page ends | The browser stays open, explains it, and reloads the page |
| The server stops, then comes back | The page reloads |
| 61 tabs opened and closed one after the other | Memory of the main process stays between 49 and 56 MiB |
| Three rounds of ten loaded tabs, reopen, restart | Pass |

## Public sites

Opened once with version 0.0.7, without an account, and looked at. Twitch was opened with Chromium 160. Nothing was signed in, accepted or sent.

| Site | Result |
| --- | --- |
| Wikipedia, GitHub, MDN, Hacker News | The page displays as expected |
| OpenStreetMap | The map displays |
| Twitch | A live channel plays after the cookies are refused |
| YouTube | The page displays up to the consent question. Playback not tested |

## Not tested

- Any site that needs an account, such as Google Docs, Figma or online banking.
- Video calls with a real camera and microphone.
- Other PCs, graphics drivers, high contrast, input methods for other languages, and moving the window between displays of different scales.
- Listening to a screen reader. `qa/accessibility-check.py` reads what Windows gives them, but nobody has used Coeur with Narrator, NVDA or JAWS yet.
