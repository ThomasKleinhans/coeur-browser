# Changelog

## Unreleased

**Security warning:** the engine is now Chromium 160.0.8195.19 of 9 December 2026. It has more security fixes than before, but not those Chrome published since. No CEF build has all of them yet. Visit only sites you trust and do not use Coeur for banking, email or other sensitive accounts. Try the password module with a test account, not with your real passwords.

- Coeur plays H.264 video and AAC sound, the formats of Twitch, of most live streams and of many news and social sites. Windows and the graphics card do the decoding, which costs little energy and memory. A PC whose graphics card does not decode H.264 plays the sound but not the picture. Films from paid services still do not play.
- The engine is now Chromium 160. Coeur builds it itself, from the public sources with a short patch, both described in the `engine` folder.

## 0.4.1

**Security warning:** the engine is still Chromium 158.0.8127.108, without the security fixes Chrome published in December 2026, several of them critical. No stable CEF build has all of them yet. Visit only sites you trust and do not use Coeur for banking, email or other sensitive accounts. Try the password module with a test account, not with your real passwords.

- Tabs, favourites, history and suggestions show the icon of each site instead of the first letter of its name. The letter stays for a site without an icon, and until you have visited a favourite once with this version. The icons are kept on this PC, protected for your Windows account. Private tabs keep their own badge and leave no icon behind.
- A favourite of the sidebar now has a page of its own, outside the tabs. It opens in any workspace, as you left it. Once opened it stays loaded, so it comes back at once. Closing it with Ctrl+W or a middle click unloads it and leaves the favourite in place.
- One click is enough while the address bar is open. It closes the list and does what you clicked on.
- A middle click on a tab closes it.

## 0.4.0

**Security warning:** the engine is still Chromium 158.0.8127.108, without the security fixes Chrome published in December 2026, several of them critical. No stable CEF build has all of them yet. Visit only sites you trust and do not use Coeur for banking, email or other sensitive accounts. Try the password module with a test account, not with your real passwords.

- **Settings > Modules** gathers the parts of Coeur you can do without. The ad blocker and the access for AI assistants moved there. A module that is off does nothing, uses no memory and shows no buttons.
- A first module to add: passwords, with a Bitwarden account or a server of your own. It fills in sign-in forms, offers to save new passwords, and has a page to search, add, change, generate, copy and share them. The key in the top bar or Ctrl+Shift+L opens it. The master password never leaves your PC, and the vault locks after an hour without use.
- The password module also has folders and favourites, and lets you create and change cards, identities, notes and fields of your own.
- It fills in a payment or a delivery address when you choose a card or an identity behind the key in the top bar. It never does so by itself.
- **New alias**, beside the username, makes an email address for that site only: your own address with a tag, or an address from SimpleLogin, addy.io, Firefox Relay or Fastmail.
- A PIN or Windows Hello can unlock the passwords instead of the master password. Both are off until you set them in **Settings > Modules > Passwords**.
- Messages that asked to open **Settings > AI assistants** now name **Settings > Modules**.

## 0.3.0

**Security warning:** the engine is still Chromium 158.0.8127.108, without the security fixes Chrome published in December 2026, several of them critical. No stable CEF build has all of them yet. Visit only sites you trust and do not use Coeur for banking, email or other sensitive accounts. This also applies to the pages an AI assistant opens.

- Coeur uses less memory. Compared with 0.2.0 at rest, one tab takes 88 MB instead of 101, and 50 tabs with 35 asleep take 403 MB instead of 430. Graphics memory drops from 55 to 34 MB and from 127 to 80 MB. Pages themselves need as much as before.
- When you have not used Coeur for 30 seconds, it gives back the memory it only kept to go faster, most of it on the graphics card. Your pages stay as they are.
- Coeur does less in the background: it measures its memory and processor use often only while you look at the figures, and it updates its window once when a page changes several things.
- Two processes that served no feature of Coeur no longer start.
- Turning off the blocking of ads and trackers now also frees the memory of its rules, about 5 MB.
- The installed program takes about 50 MB less disk space and the download about 13 MB less, without the language files that Coeur never used.

## 0.2.0

**Security warning:** the engine is still Chromium 158.0.8127.108, without the security fixes Chrome published in December 2026, several of them critical. No stable CEF build has all of them yet. Visit only sites you trust and do not use Coeur for banking, email or other sensitive accounts. This also applies to the pages an AI assistant opens.

- AI assistants such as Claude and ChatGPT can use Coeur directly: open and read pages, click, write, and take pictures, without a window or an extension. **Settings > AI assistants** has the switch, off by default, and the setup to copy for each of them. They have a profile of their own and never see your tabs or the sites where you are signed in. Coeur asks you before it signs in, pays, sends, deletes or downloads something, and an icon near the clock stops everything at once. While the access is off, nothing runs and no port is open.
- Coeur works better with screen readers such as Narrator and NVDA. Panels, questions, messages, search results in the page and suggestions are announced when they appear. Buttons that had the same name now say what they act on, for example **Close** followed by the title of the tab.
- F6 and Shift+F6 move the keyboard between the page, the messages above it, the address bar and the tabs.
- An installation or an update no longer waits for an assistant that is connected but idle. The assistant has to connect again afterwards.

## 0.1.1

**Security warning:** the engine is still Chromium 158.0.8127.108, without the security fixes Chrome published in December 2026, several of them critical. No stable CEF build has all of them yet. Visit only sites you trust and do not use Coeur for banking, email or other sensitive accounts.

- Coeur updates itself when it was installed with `install.cmd`. Once a day it asks GitHub for a new version, downloads it in the background and installs it when you quit. **Restart to update**, in the **⋯** menu, installs it at once and brings your tabs back. **Settings > General** has a switch, a button to check now and the state of the download. A copy that runs without being installed only says that a new version exists.
- Version 0.1.0 cannot update itself. Install this one by hand a last time: close Coeur, then run `install.cmd` from the new zip.

## 0.1.0

**Security warning:** the engine, Chromium 158.0.8127.108, is missing the security fixes Chrome published in December 2026, several of them critical. No stable CEF build has all of them yet. Visit only sites you trust and do not use Coeur for banking, email or other sensitive accounts.

- The window moves when you drag an empty part of the top bar. A double click maximizes or restores it, and it snaps to the edges of the screen like other windows.
- `install.cmd`, in the zip, installs Coeur for the current Windows user without administrator rights, with a Start menu shortcut. It also updates an installed version. Uninstall from the Windows settings. Tabs, favourites and site data stay.
- Unused tabs now go to sleep by themselves, which is on by default. Coeur first checks that a reload loses nothing: typed text, playing media, calls, downloads, unsaved work and sites that may notify you keep a tab awake. **Settings > Sleep and memory** has a switch and the limits, and **Keep awake** protects one tab. This replaces **Can sleep by itself**.
- A tab whose reload gets no answer when it wakes is loaded again after three seconds.
- Import favourites from Chrome, Edge, Brave, Vivaldi, Chromium, Opera, Firefox, Zen, LibreWolf and Waterfox, with their folders. The favourites page groups them by folder.
- The star that adds a page to the favourites is next to the address bar only, no longer among the tiles of the sidebar.
- The sidebar, back, forward and reload buttons stay in place, in line with the address bar, when the sidebar opens or closes.
- Coeur has a logo. The program, its window and the taskbar show its icon, and Windows shows its own name and version instead of those of CEF.

## 0.0.7

- New interface for every panel, page and question, in dark and light themes. A **⋯** menu replaces the extensions button.
- The tab list scrolls instead of being split into pages. Right-click a tab for its actions.
- The address bar suggests your tabs, favourites and history while you type. Nothing is sent before you press Enter.
- Added find in page (Ctrl+F) and zoom (Ctrl+Plus, Ctrl+Minus, Ctrl+0).
- Workspaces have a colour you choose, and can be renamed, moved and deleted.
- History and favourites have their own pages with search. History shows times and can be erased line by line.
- Settings have five sections, including the search engine, answers given to each site, limits for automatic sleep and all shortcuts.
- A panel for each site shows the connection, its permissions and blocked requests.
- A tab that wakes after sleep returns to its reading position and keeps its back and forward history. Closing the browser keeps the position of sleeping tabs, not their history.
- A tab can sleep again after you follow a link in it. Pages with typed text, and pages reached by submitting a form, still stay loaded.
- Added downloads. Windows asks where to save each file, and the downloads list (Ctrl+J) shows progress, errors, cancel and show in folder. Closing a tab or the window during a download asks for confirmation.
- Sites can ask for the camera, microphone, location, notifications or clipboard. The answer is remembered per site and can be changed in its panel or in the settings.
- The settings can erase the history, or all browsing data.
- Requests to known ad and tracker addresses are blocked, with EasyList and EasyPrivacy. The panel of a site shows the count and can allow ads there. The settings turn blocking off.
- Added printing with the Windows dialog (Ctrl+P).
- Added private tabs (Ctrl+Shift+N). They keep cookies and site data in memory, apart from other tabs, and are not recorded or restored.
- Chromium no longer contacts Google by itself, nor keeps its own list of visited addresses. Erase all browsing data once to remove what earlier versions left.

## 0.0.5

- Added a burgundy dark shell, a compact sidebar and workspace indicators.
- Added persistent workspaces, tab movement, ordering, pinning and reopen across restarts.
- Added favourites, bounded browsing history and a native search and command palette.
- Deferred split view and peek. Unavailable controls remain visible and disabled.
- Renamed the project to Coeur Browser. The crate is `coeur-browser`, the staged program is `coeur_browser.exe`, settings use the `COEUR_BROWSER_` prefix and the comparator selects this browser with `--browser coeur`.
- The default profile is now `%LOCALAPPDATA%\CoeurBrowser`. Data in the previous default folder is not moved automatically. Benchmark commands for revisions before the rename need the comparator from the same revision.
- Rebuilt the native shell from the dark Windows design: navigation in the sidebar, four favourite tiles, an address bar with the site and title, one colour per workspace, rounded page corners and native-size caption buttons.
- Moved history, theme, settings and the command palette to a menu behind the extensions button. New profiles start in the dark theme, and load errors say what went wrong.
- Licensed the project under the GNU General Public License, version 3.
- Translated the interface and test fixtures to English. The palette prefixes are now `favourites:`, `history:` and `rename`. Workspaces that already have a name keep it.
- Added continuous integration and downloadable Windows releases.

## 0.0.4

- Fixed initial Windows window placement and browser viewport layout to address the blank page at startup on mixed-DPI displays.
- Added a native vertical tab sidebar, connection scheme and tab-state indicators, and a compact settings panel.
- Added light and dark browser chrome with a theme preference stored in the protected session.
- Added a reproducible 50-tab mixed workload for release performance checks.

## 0.0.3

- Added explicit per-page auto sleep consent, manual sleep, and persisted per-tab protection. Sleeping tabs remain selectable and reload their retained URL on demand.
- Added least-recently-used eviction under configurable private commit, live-view, and idle thresholds, with a cooldown and conservative eligibility checks.
- Added a native resource row with observed process-tree private commit and CPU, live and sleeping views, and the most recent sleep reason.
- Added an opt-in release benchmark for fully loaded and managed loopback workloads and a shared process-tree comparator for Coeur Browser, Zen, Firefox, and Chrome.

## 0.0.2

- Added native tab controls, selection and cycling, close and reopen, and keyboard shortcuts.
- Added Windows DPAPI-protected session snapshots with automatic active-tab restore and on-demand creation of the other views.
- Replaced the prototype's Chromium toolbar with native Views controls for URL entry, configurable HTTPS search, navigation, and load status.
- Added top-level HTTP(S) validation, conversion of eligible user-initiated links to tabs, and status messages for blocked pop-ups, disabled downloads, load errors, and renderer termination.
- Added a renderer-token probe and a release-only integration procedure for history, three ten-tab cycles, restart and last-tab exit.

## 0.0.1

- Established the native Windows x64 proof of concept with the CEF bootstrap, sandboxed process setup, windowed web rendering, and basic Chromium navigation controls.
- Added the release staging script, loopback smoke test, and process-tree benchmark.
