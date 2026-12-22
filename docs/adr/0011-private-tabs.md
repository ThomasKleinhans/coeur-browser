# 0011 · Private tabs

Adopted for v0.0.6, because `qa/private-check.py` shows the isolation holds.

## Decision

A private tab uses a separate CEF request context without a storage path, which Chromium keeps in memory. All private tabs share it, so a sign-in works across them. It is dropped when the last one closes, and the next private tab starts empty. Links opened from a private tab stay private. If the context cannot be created the page does not open: it never falls back to the normal profile.

Private tabs carry a **Private** label and sit beside normal tabs. They are left out of the saved session, history and recently closed tabs. Permission answers are not remembered, and a site's ads can only be allowed from a normal tab.

## Checked

Pages on one site write cookies, local and session storage, IndexedDB, the Cache API, a service worker, the network cache and a title.

- Normal and private tabs do not see each other's data.
- A private tab opened after the others closed sees none of theirs.
- No marker is found in any file of the profile after a normal exit, nor after the process is killed. The same search finds the markers of normal pages.
- Private tabs are not restored.

## Limits

- Private tabs hide activity from this browser's own records only. Sites, the network and the search provider still see it.
- Downloaded files and favourites added from a private tab stay. Downloads stay listed until cleared or until the browser closes.
- Memory can reach the Windows page file, hibernation file or crash reports. The check covers the browser's profile only.
- **Ctrl+T** in a private tab opens a normal tab.
