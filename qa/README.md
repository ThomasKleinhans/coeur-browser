# Windows checks

Run these from the repository root in an interactive Windows 11 x64 developer
PowerShell 7 session, after staging a release build with `. .\build.ps1`. Each
check uses a fresh temporary profile and local pages. Keep the test window
visible, and close other copies of the build first.

```powershell
$exe = (Resolve-Path .\target\release\coeur_browser.exe).Path
```

To keep the test window away from the display you are working on, give a
physical point of another display. The window opens there directly, and an
invalid value opens no window at all:

```powershell
$env:COEUR_BROWSER_SCREEN = '-960,700'
```

## Moving the window

```powershell
python qa/window-check.py --exe $exe
python qa/window-check.py --exe $exe --mouse
```

Requires Python 3.11 or later. The first command checks where the top bar moves
the window, where controls keep their clicks, and the double click. The second
also drags the window with the real mouse for about three seconds: move,
maximize, restore and snap. It waits until nobody has used the PC for a minute.

## Package and setup

```powershell
.\tools\package.ps1
.\qa\setup-check.ps1
```

Installs the zip in temporary folders, launches it, updates it by hand and as
the browser does when it quits, tries damaged copies, then uninstalls it and checks that the data stays. It adds an entry to the
installed apps of Windows for the duration of the check, and refuses to run when
Coeur is installed.

## Automatic updates

```powershell
try {
    cargo build --locked --release --features tab-smoke
    if ($LASTEXITCODE) { throw 'Test build failed' }
    .\tools\package.ps1
    python qa/update-check.py
} finally {
    . .\build.ps1
    .\tools\package.ps1
}
```

Requires Python 3.11 or later and `COEUR_BROWSER_SCREEN`. Installs that build in
temporary folders and offers it made-up versions from a local server: a cut
download, a damaged one, quitting halfway, the installation on exit and the
restart. Only the `tab-smoke` build accepts another address than GitHub. Never
publish that package. Like the setup check, it refuses to run when Coeur is
installed.

## Smoke test and startup benchmark

```powershell
.\qa\browser-check.ps1 -Exe $exe -Mode Smoke
.\qa\browser-check.ps1 -Exe $exe -Mode Benchmark -Runs 3
```

The page reports readiness after two animation frames. The harness then closes
the window normally and allows 15 seconds for the process tree to exit. The
benchmark settles for five seconds and samples for ten. It reports private
committed memory, CPU as a percentage of one logical core, process counts,
startup and shutdown times. Private commit is not resident memory, and
processes that live between two samples can be missed.

## Tab lifecycle

```powershell
try {
    cargo build --locked --release --features tab-smoke
    if ($LASTEXITCODE) { throw 'Test build failed' }
    .\qa\browser-check.ps1 -Exe $exe -Mode Tabs
} finally {
    . .\build.ps1
}
```

The `tab-smoke` feature drives navigation, three cycles of ten tabs, reopen,
and a restart that must load only the selected tab. The last step restores the
normal build.

## Waking a sleeping tab

```powershell
try {
    cargo build --locked --release --features tab-smoke
    if ($LASTEXITCODE) { throw 'Test build failed' }
    python qa/wake-check.py --exe $exe
} finally {
    . .\build.ps1
}
```

Requires Python 3.11 or later. Checks position, history, session storage and
submitted forms after sleep, then the position after a restart.

## Automatic sleep

Build with `tab-smoke` as above, then:

```powershell
python qa/sleep-check.py --exe $exe
python qa/sleep-check.py --exe $exe --stress 3
```

Opens pages that lose nothing on reload and pages with something to lose, and
checks which ones sleep. The second command puts 35 tabs to sleep and wakes them,
several times, and counts the reloads that had to be asked twice.

## Sidebar

Build with `tab-smoke` as above, then, on a display at 100%:

```powershell
python qa/sidebar-check.py --exe $exe
```

Requires `pillow`. Checks site icons, the middle click, clicks while the address
bar is open, and the pages of the favourites, also after a restart. It sends the
clicks as messages and does not touch the mouse.

## Downloads

Build with `tab-smoke` as above, then:

```powershell
python qa/downloads-check.py --exe $exe
```

That build saves in a temporary folder without the Windows dialog. The check
covers names, the web origin mark, cancel, broken transfers and the
confirmation before closing. Check the save dialog by hand in a normal build.

## Permissions and data erasure

Build with `tab-smoke` as above, then:

```powershell
python qa/privacy-check.py --exe $exe
```

Keep the window visible: Chromium holds back questions from a hidden page. Run
one check at a time. No camera, microphone or clipboard is used.

## Ad and tracker blocking

Build with `tab-smoke` as above, then:

```powershell
python qa/blocking-check.py --exe $exe
```

Covers blocking on, off and for one site, a redirect, a frame and a restart.

## Private tabs

Build with `tab-smoke` as above, then:

```powershell
python qa/private-check.py --exe $exe
```

Compares what normal and private tabs can read, then searches the profile for
traces after a normal exit and after the process is killed.

## Requests made without a page

Build with `tab-smoke` as above, then:

```powershell
python qa/network-check.py --exe $exe
```

Run it, and the private tab check, after each CEF update.

## Web features and recovery

```powershell
python qa/compatibility-check.py --exe $exe
```

Requires `psutil` and `pillow`. Works with a normal build. Uses each web feature
on a local page, then ends the process of a page and stops its server. It also
fails when a known gap starts working. Update the
[compatibility report](../docs/compatibility.md) with the result.

## Videos

```powershell
python qa/media-check.py --exe $exe
```

Requires `pillow` and a graphics card that decodes H.264, so it does not run on
the build server. Works with a normal build. Plays a small H.264 and AAC file,
then the same as a stream, and raw AAC sound as web radios send it. It checks the pictures, the sound, that both stay
together, a jump, and dropped pictures. The sound is analysed in the page and
never reaches the speakers.

The samples in `qa/media` were made for this check with FFmpeg: six seconds with
a white flash and a tone at the start of each second, and two seconds of a tone.

## AI assistants

Build with `tab-smoke` as above, then:

```powershell
python qa/assistant-check.py --exe $exe
```

Speaks to the browser as an assistant does: the switch and the key, reading and
using pages, the questions to the user, local addresses, the sandbox, the stop
and the end of unused pages. It opens no window, because the answers of the user
come from a file. `--only sending` runs one part, and `--show` prints what the
assistant receives. The real dialog and the notification near the clock need a
look by hand.

## Passwords

Build with `tab-smoke` as above, then:

```powershell
python qa/passwords-check.py --exe $exe
python qa/passwords-check.py --exe $exe --memory
```

Requires `cryptography`, and `psutil` for the second command. Runs a local server
that speaks the protocol of Bitwarden, with a made-up account: sign-in with a code,
filling in, the site and frame rules, saving, sharing, the bin, the lock, working
without the server, and the module turned off. A last run covers folders,
favourites, other kinds of items, cards and addresses in pages, an alias from a
made-up service, and the PIN. It then searches the requests and the profile for
passwords. Windows Hello asks a person, so it needs a try by hand. `--memory` also measures the browser with the module
absent, locked and unlocked. Never point it at a real account.

## Every view

Build with `tab-smoke` as above, then:

```powershell
python qa/scenes.py $exe target/scenes
```

Requires `pillow`. Captures the 55 views in both themes, with made-up data. Look
at the pictures: the check only fails when a view is missing.

## Accessibility

```powershell
python qa/accessibility-check.py --exe $exe
```

Build with `tab-smoke` as above. Reads the 55 views through UI Automation, as a
screen reader does. Checks that every control has a name of its own, that what
appears is announced, and that F6 moves the keyboard. `--show` prints every
control. It takes about a minute and opens windows, and says nothing about the
comfort of a real screen reader.

## Sandbox

```powershell
.\qa\sandbox.ps1
```

Checks that renderers run with restricted tokens and that no child process has
a switch that weakens the sandbox.

## Workspaces

```powershell
python qa/workspace-check.py --exe $exe
```

Requires Python 3.11 or later with `psutil` and `pillow`. It drives the keyboard
shortcuts and checks workspaces, favourites, history, compact mode and restart.
Leave keyboard focus with the test window. Captures go to `target/workspace-check`.
