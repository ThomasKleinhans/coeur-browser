# 0013 · Panels, pages and lists

Replaces the parts of [0004](0004-native-shell.md) and [0005](0005-workspaces.md) about the paged tab list, the settings panel and the palette. The runtime does not change: windowed CEF Views, no web content in the interface.

## Decision

- **A screen is data.** `src/controls/screens` turns the state into a list of items with fixed places. `src/controls/surface.rs` compares it with what is shown and changes only the views that differ, so typed text and focus survive an update. The same description is measured and checked in unit tests without a window.
- **Panels are overlays made on demand.** A panel, and the transparent button behind it that closes it, exist only while it is open. History, favourites and settings replace the page in the content area, and the page stays loaded.
- **Lists scroll by moving their content.** The scroll bar of the toolkit follows the Windows colours, not ours. The scroll view only clips. The wheel is read from the messages of the window, because the toolkit does not report it. The observer changes nothing and does no work of its own.
- **One rule for the keyboard.** While a panel is open it holds the keyboard, and a page that takes it gives it back. A page that loads never takes it. Otherwise text typed right after Ctrl+T could reach a site.
- **Suggestions stay local.** They come from open tabs, favourites and history. No request leaves before Enter.

## Cost

Measured with `benchmarks/compare.py` against the previous version on the same PC, one after the other, with the benchmark page. Private memory of all processes, median and range:

| Tabs | Before | After |
| --- | --- | --- |
| 1, four runs | 238 MiB (231 to 244) | 232 MiB (228 to 237) |
| 10, two runs | 497 MiB (493 to 501) | 501 MiB (501 to 502) |
| 50, most of them asleep, two runs | 338 MiB (333 to 344) | 340 MiB (338 to 342) |

With one set of views per tab, 50 tabs used 20 MiB more. Only the rows on screen, and one on each side, now have views, and they move to other tabs as the list scrolls. The remaining differences are within the variation between runs. No timer or animation was added.

## Security

- The observers of window messages belong to the browser's own thread. They read right clicks and the wheel, never keys, and pass every message on unchanged.
- No dependency was added. The interface still has no script binding.
- Typed text, suggestions and searches in the history stay in memory and are never logged.

## Limits

- Two lists of one panel cannot scroll at once, and there is no kinetic scrolling.
- The position mark is not a control. Use the wheel or the keyboard.
- Menus of a right click are drawn by CEF with our colours.
- Chromium stores the zoom of each site in the profile, private tabs excepted. Erasing the history keeps it, erasing all browsing data removes it.
