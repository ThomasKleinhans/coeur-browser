# 0007 · Downloads

Adopted for v0.0.6. Chromium transfers files. The shell decides what may start, asks where to save, and shows progress.

- Every download opens the Windows save dialog. A page can suggest a name and never a folder. Path separators, reserved device names, trailing dots and invisible direction marks are removed from the suggestion.
- One save dialog at a time. Further downloads are refused with a message until it is answered, so a page cannot stack dialogs.
- The browser never opens a downloaded file. **Show in folder** selects it in Explorer. Chromium adds the Windows mark for files from the web, which the integration check reads back.
- The list lives in memory for the current run, with at most 50 finished entries. It is not saved.
- CEF stops reporting a transfer when its page closes. Closing a tab or the window during a transfer therefore needs a second request, which cancels it. A downloading tab does not sleep.
- There is no pause or resume, and no reputation check of files. Windows security still scans what it is set to scan.

Links to other programs, such as `mailto:`, stay blocked. Only HTTP and HTTPS pages open in tabs.
