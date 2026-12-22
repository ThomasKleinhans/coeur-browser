# 0014 · Automatic sleep without approval

Adopted for v0.0.8. Replaces the approval described in the [resource manager decision](0003-resources.md). Waking stays as in [0006](0006-wake-restoration.md).

## Problem

A tab slept by itself only after the user allowed it, once, for one page. Hardly any tab was ever eligible, so the memory limits had no effect in daily use.

## Decision

Automatic sleep is on by default, also for existing profiles. A switch turns it off, and **Keep awake** protects one tab. The limits and the choice of the least recently used tab do not change.

A tab can sleep only when a reload is expected to lose nothing. Coeur checks this twice.

1. What the browser already knows. A tab stays loaded when it is selected, protected, loading, in error, playing sound, capturing, downloading, reached by submitting a form, or was typed in. So does a site that is allowed to send notifications.
2. What the page says. A script runs once in each frame, just before sleep. It looks for edited fields, playing media, a detached player, a PDF, a large canvas that was used, and a missing connection. A second pass asks the page whether it would warn before leaving. No answer, or an unknown one, keeps the tab loaded.

The script runs in the renderer and returns one number. No page text, address or field value leaves the page. Nothing runs in a page that is not about to sleep.

A refused tab is asked again after five times the cooldown. Automatic sleep never ends a process shared with another tab.

A wake sends a reload. When the page has not started to load after three seconds, its address is loaded instead. Two earlier defects, a load stuck with 35 sleeping tabs and a crashed page that did not reload, were never reproduced. Their cause is unknown and this is only a safeguard.

## Measured

Medians of two runs on one computer, with small local pages, 50 tabs and one selected. Private memory covers every process.

| State | Private memory | Private working set |
| --- | --- | --- |
| 50 loaded tabs | 1,521 MiB | 942 MiB |
| 49 of them asleep | 338 MiB | 176 MiB |

A loaded tab costs the same as in v0.0.7. The gain comes from tabs that now sleep. Real sites use more memory than these pages, and the default limits keep up to 12 tabs loaded.

`qa/sleep-check.py` puts 10 kinds of pages to sleep and keeps 15 others awake. Its stress mode slept and woke tabs 105 times without a stuck reload.

## Limits

- Text typed in a page keeps it loaded until the next page, even when the text was sent.
- Fields inside closed shadow roots, and work that a page keeps only in script memory without a warning, are not seen.
- Positions inside scrollable parts of a page are lost, as in 0006.
- A page can prevent its own sleep by always warning before leaving.
