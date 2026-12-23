# 0019 · Cost of a browser at rest

Most of the time a browser waits. This decision covers what Coeur keeps in memory and does while nobody uses it. Security limits stay as they were: the sandbox, the separation of sites and the certificate checks are not a way to save memory.

## Decisions

1. **No process that serves nothing.** Chromium starts a page process ahead of time and an extension process for features Coeur does not offer. Both are off. Opening a tab takes as long as before.
2. **Caches go back after 30 seconds without use.** Chromium keeps graphics memory and other caches until the computer runs short. Coeur sends it that signal once after each period of use, with the DevTools method `Memory.simulatePressureNotification` at its lower level. The higher level frees no more. Pages keep their state, and a page that moves meanwhile does not skip a frame.
3. **Measure when it matters.** The process figures are taken every two seconds while they are on screen, every ten when a memory limit can put a tab to sleep, and every minute otherwise. Over a limit, both the figures and the tabs are checked every two seconds, so that tabs go to sleep as soon as before. Opening the menu asks for new ones at once. The regular check of the tabs runs every ten seconds instead of two.
4. **Filter rules only while they are used.** They leave memory when blocking is turned off. Turning it on again reads them first, then loads the page again.
5. **Images of the interface for one display scale.** They are drawn again when the window moves to a display with another scale.
6. **One drawing for several changes.** A page reports its address, title and state in a row. The interface is updated once for all of them.
7. **English texts only in the package.** CEF comes with 220 language files. It opens the English one, whatever the language of Windows.
8. **The program is optimized as a whole**, with link-time optimization. Release builds take about a minute.

## Results

Median of three runs on a Windows desktop that is not shown, 45 seconds after the last page was ready, with `benchmarks/mixed.html`. Memory is the private working set of all processes, in MiB.

| | Memory, 0.2.0 | Memory, now | Graphics memory, 0.2.0 | Graphics memory, now |
|---|---|---|---|---|
| 1 tab (now: two runs) | 101 | 88 | 55 | 34 |
| 50 tabs, 35 asleep | 430 | 403 | 127 | 80 |
| 50 tabs, all loaded | 1,074 | 1,058 | 125 | 74 |

The processor stays under 0.5% of one core with one tab, before and after, which is too little to compare. Tabs go to sleep at the same pace as before.

## Tried and left out

- **One process per site.** It takes 50 tabs of one site from 1,074 to 563 MiB. A crash or a blocked page would then stop every tab of that site, and a tab that shares its process cannot sleep, which saves more with the default settings.
- **Reading filter rules already prepared.** They load 66 ms sooner and take as much memory, for 5 MB more in the program.
- **Chromium settings without a measurable gain:** limits on the number of processes, small device mode, code optimized for size, a fixed amount of graphics memory, its own memory saver, and drawing without the graphics card.

## Limits

- Pages take most of the memory of a session with many loaded tabs. Only sleep reduces that.
- The figure in the menu can be a minute old for a fraction of a second.
