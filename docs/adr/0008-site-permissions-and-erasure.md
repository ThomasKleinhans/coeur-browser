# 0008 · Site permissions and data erasure

Adopted for v0.0.6.

## Permissions

A page can ask for the camera, microphone, location, notifications or clipboard. The question appears in the native shell, above the page, with **Allow**, **Block** and **Not now**. Only **Allow** and **Block** are remembered, per scheme, host and port, in the protected session file. Chromium also stores answers to its own prompts in the profile. **Reset site permissions** removes both.

- Any other request is refused, screen and system audio capture included.
- A site embedded in another one can only ask for the camera and microphone, and is asked about each time.
- One question per tab. A question ends when its page navigates, closes or crashes. A page waiting for an answer does not sleep.
- **Allow** is ignored during the first half second a question is visible, so a page cannot place it under a click.
- Long addresses keep their end, which identifies the site.

## Erasure

**Erase history** clears visited pages and recently closed tabs, and saves the session at once. **Erase browsing data** needs a second click. It also clears permissions, cookies, saved HTTP sign-ins, certificate exceptions and the network cache immediately. Open tabs, favourites, workspaces, preferences and downloaded files stay.

CEF can clear site storage only one origin at a time and cannot list the origins. The rest, such as local storage and IndexedDB, therefore goes with Chromium's `Default` and `segmentation_platform` folders when the browser quits, or at the next start if that failed. Each folder is renamed before it is deleted: Windows refuses the rename while another process uses it. A link in its place is left alone. The folder is deleted normally, not overwritten.

`clear_http_cache`, `clear_http_auth_credentials` and `close_all_connections` crash CEF 158.0.7 when called without a callback. The first two get one. The third is not used.
