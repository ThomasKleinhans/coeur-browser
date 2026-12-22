# 0009 · Ad and tracker blocking

Adopted for v0.0.6.

## Decision

Network requests are checked with [adblock-rust](https://github.com/brave/adblock-rust) (MPL-2.0) against EasyList and EasyPrivacy, before Chromium sends them. Blocking is on by default. The settings show how many requests were blocked on the page, allow ads on one site (scheme, host and port) or turn blocking off everywhere. The page reloads after a change, which loses unsaved input. Both choices are kept in the protected session file.

The lists are part of the program. The browser never downloads them, so no list server learns when it runs. They are refreshed with `python tools/update-filters.py` before a release, and age between releases. Both lists are dual licensed under GPL-3.0-or-later and CC BY-SA 3.0-or-later ([licence](https://easylist.to/pages/licence.html)). The files keep their notices.

## Measured in a separate program

| | |
| --- | ---: |
| Parsing both lists, once per start on its own thread | 91 ms |
| Memory of the engine | about 9 MiB |
| One request | under 2 µs |

A prepared binary cache loads in 20 ms, but adds a 6.6 MiB file tied to the library version. It is not used.

## Limits

- Only requests are blocked. Page elements are not hidden, so empty spaces and ads served by the site itself can remain. Rules that need script injection, replacement resources or content security policies do nothing.
- Requests made by service workers are not covered. Requests pass while the lists load at startup.
- The address of a page and downloads are never blocked.
- Requests are judged against the address of the tab. An embedded frame counts as part of the page around it.
- A blocked script can break a site. Allow ads on that site to restore it.
- The count is of requests. Chromium can ask twice for the same file.
