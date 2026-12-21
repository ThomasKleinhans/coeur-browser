# Windows smoke test and benchmark

Run these commands in an interactive Windows desktop session from the repository root.
Use the release executable and keep its packaged CEF files present.

```powershell
$exe = (Resolve-Path .\target\release\coeur_browser.exe).Path
pwsh -NoProfile -File .\qa\browser-check.ps1 -Exe $exe -Mode Smoke
pwsh -NoProfile -File .\qa\browser-check.ps1 -Exe $exe -Mode Benchmark -Runs 3
```

Each run serves the same static HTML on a random loopback port and uses a new profile.
The fixture reports readiness after JavaScript runs across two animation-frame callbacks.
The harness requests normal window closure and allows 15 seconds for the observed process
tree to exit. If a run fails, the harness attempts to terminate its remaining processes
and remove the test profile.

The benchmark settles for five seconds and samples about four times a second for ten
seconds. It reports per-run median and peak private bytes in MiB, mean CPU as a percentage
of one logical core, observed process counts, and startup and shutdown timing. Private bytes
measure committed private memory. Physical memory residency requires a separate metric.
The summary reports the median and range across runs.

Keep the window visible during benchmark runs. For comparisons, use the same OS, GPU and
driver, power mode, display scale, window size, CEF version, and benchmark parameters.
Record those settings with the JSON output. Each launch starts with a fresh browser profile.
Windows can retain file and driver caches across runs. Report cold and warm OS-cache runs
separately when comparing them.

Process-tree samples can miss a process that starts and exits between snapshots. A process
that exits between samples can also leave some lifetime CPU time uncounted. The smoke
signal checks page execution. Visually verify the page, address entry, back, forward,
reload, pointer and keyboard input, and resizing in the manual demonstration.

## 0.0.1 reference run

[Raw measurements and binary hashes](baseline.json) come from Windows 11 build 26300,
Rust 1.100.1, Chromium 158.0.8127.108, an RTX 3070 with driver 32.0.16.1692,
and High performance power mode. The default window requested 1100 by 760 DIPs.
Display scaling was not independently recorded. The three fresh profiles shared
the OS file cache. Each run saw 11 distinct processes over its lifetime and up to
eight concurrently during measurement.

| Metric | Median across runs | Range |
| --- | ---: | ---: |
| Private committed memory (MiB) | 257.53 | 252.86–277.12 |
| CPU (% of one logical core) | 7.12 | 5.57–11.30 |
| Fixture ready (ms) | 622 | 619–1798 |
| Tree exit (ms) | 157 | 155–158 |

Peak sampled private commitment was 281.73 MiB. This short interval includes
fresh-profile background activity. It cannot establish long-term idle cost or
savings relative to another browser. An earlier development smoke run took
25.25 seconds to signal readiness. Its cause is unknown.
