# 0006 · Restoring a tab after sleep

Adopted for v0.0.6. Replaces the "close the view and load the address again" part of the [resource manager decision](0003-resources.md). Protection and eviction rules stay the same. Consent is superseded by [0014](0014-automatic-sleep.md).

## What CEF allows

Measured on CEF 158.0.7 with loopback pages:

| Method | History | Position | Typed text |
| --- | --- | --- | --- |
| Close the view, load the address in a new one | Lost | Lost | Lost |
| Keep the view, end its renderer, reload | Kept, both directions | Lost, restored by us | Lost |
| Keep the view, end its renderer, return to the history entry | Navigation never starts | | |
| Same, through a blank page first | Forward history lost | Kept | Kept, payment card and one-time code fields included |

CEF has no call that writes navigation entries, so history survives only while Chromium's browser-side page exists.

## Decision

Sleep measures the scroll offset with the DevTools method `Page.getLayoutMetrics`, then ends the renderer with `Page.crash`. The view stays, hidden and without a renderer. Selecting the tab reloads it and scrolls to the saved offset, for at most two seconds and only until the reader touches the page. DevTools is used in process through CEF. No debugging port is opened.

Typed text is not restored. The only method that brings it back also brings back payment fields and drops the forward history. Pages with observed input therefore still cannot sleep.

A renderer can serve several tabs. The shell compares the renderer IDs of every live frame and ends a renderer only when no other tab uses it. Otherwise it closes the view as before, and only the position survives. A page that does not answer within three seconds stays loaded. A page reached by submitting a form stays loaded, because a reload would send the form again.

Observed input now belongs to one document. Navigating to a new page clears it, so a tab where a link was clicked can sleep again after consent.

## Cost and limits

- In a 50-tab managed run with 49 sleeping tabs, medians of private memory were 412 and 422 MiB, against 406 to 527 MiB when views were closed. Restore time stayed under 100 ms. This is one computer and few runs.
- In the matched 35-tab workload, history length, position and session storage came back as in the recorded Firefox run. `history.state` and the draft did not.
- Page scripts restart. `beforeunload` and `pagehide` do not run when a renderer is ended. Pages receive `visibilitychange` earlier, when they leave the screen.
- History does not survive closing the browser. The position of a sleeping tab does, in the protected session file.
- Positions inside scrollable page regions and embedded frames are not restored.
