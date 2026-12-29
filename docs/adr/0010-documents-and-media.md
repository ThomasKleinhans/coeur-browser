# 0010 · Printing, PDF and media

Adopted for v0.0.6.

## Printing

Ctrl+P and the menu open the print dialog of Windows for the current page. It can also save a PDF through **Microsoft Print to PDF**. There is no preview inside the browser. The browser window stays disabled until the dialog closes. Quitting meanwhile takes effect once it closes. If the dialog itself is killed, the browser can stay blocked and must be ended from the Task Manager. A page can open the dialog, but cannot print without the user.

## PDF

Chromium's own viewer shows PDF files, inside its sandbox.

## Media

Observed with CEF 158.0.7. Since v0.5.0, H.264 and AAC play with the decoders of Windows, see [0023](0023-windows-decoders.md):

| Format | Available |
| --- | --- |
| VP9, AV1, Opus, MP3 | yes |
| H.264, HEVC, AAC | no |
| Protected video (Widevine) | no |

The distributed CEF build leaves out H.264, HEVC and AAC, which need patent licences. Sites that offer nothing else show a player error. Widevine needs an agreement with its owner. The browser does not bundle or download it, so paid streaming services do not play. Adding either is a separate decision with legal consequences.
