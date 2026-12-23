# Benchmarks

`compare.py` measures the whole process tree of Coeur Browser, Zen, Firefox or
Chrome with the same local pages and a fresh isolated profile per run. It needs
an interactive Windows desktop and Python 3.11 or later with `psutil`.

Build the instrumented DLL after staging the regular release, and run
`. .\build.ps1` again afterwards to restore the normal build.

```powershell
. .\build.ps1
cargo build --locked --release --features resource-bench
python .\benchmarks\compare.py --browser coeur --tabs 50 --runs 3 --out target/loaded-50.json
python .\benchmarks\compare.py --browser coeur --tabs 50 --runs 3 --managed --out target/managed-50.json
python .\benchmarks\compare.py --browser firefox --tabs 50 --runs 3 --out target/firefox-50.json
```

- `--managed` lets Coeur Browser put eligible tabs to sleep. Compare it
  separately from runs where every tab stays loaded.
- `--exe` takes the absolute path of a nonstandard install.
- `--matched` compares Coeur Browser and Firefox with the same 35 of 50 tabs
  discarded, and records which page state comes back. Firefox also needs
  `selenium` and `--geckodriver` with the path of a local GeckoDriver.

`COEUR_BROWSER_SWITCHES` gives the instrumented build more Chromium settings, to
compare them without building again, for example
`disable-features=A,B;renderer-process-limit=8`. Give a run at least 45 seconds
of `--settle` to include the release of the caches after 30 seconds without use.

Quick check of launch, readiness, measurement and shutdown:

```powershell
python .\benchmarks\compare.py --browser coeur --tabs 1 --runs 1 --settle 1 --seconds 2 --timeout 30 --out target/quick.json
```

Run browsers one after the other with the same tab count, window size, settle
time and sample time. Record the Windows build, GPU driver, power mode and
display scale with the results, and use several runs.
