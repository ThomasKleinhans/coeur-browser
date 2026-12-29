# Security updates

Its engine is Chromium, which receives security fixes every week or two, so an old copy of Coeur has publicly known vulnerabilities. Installed copies [update themselves](adr/0016-automatic-updates.md) once a new version is published, but somebody has to publish it. This page says how to notice an update, build it and hand it over.

## Notice

```powershell
python tools/check-updates.py
```

Compares the engine with Chrome and with the CEF builds, and looks up every Rust dependency in [OSV](https://osv.dev). Run it once a week and before each release. It changes nothing. Read the [Chrome release notes](https://chromereleases.googleblog.com) to know how serious the missing fixes are.

CEF does not follow every Chrome version. Between two CEF branches, no build may hold the latest fixes. Until one exists, any version handed over must carry a clear warning in the README and its release notes. Tell the people who have a copy to use another browser for untrusted sites.

| Severity | Aim |
| --- | --- |
| Used in attacks, or critical | Start as soon as a CEF build has the fix |
| High | Within a week of the build |
| The rest | With the next version |

## Update the engine

1. Create a branch from `main`, such as `fix/cef-160`.
2. Choose the newest stable version for Windows x64 on [CEF Automated Builds](https://cef-builds.spotifycdn.com/index.html), and the [`cef` crate](https://crates.io/crates/cef/versions) made for that branch. When there is none yet, the crate of an earlier branch works as long as CEF still offers its API version: Coeur refuses to start otherwise.
3. Build that version [with the decoders of Windows](../engine/README.md). It takes several hours. The public build of the same version is enough to run the checks meanwhile, except the one about videos.
4. Publish the archive as a **prerelease** of this repository, with a tag that does not start with `v`, such as `cef-160.1.0`. Installed copies ignore prereleases. Then change these together: the crate version in `Cargo.toml`, the address and SHA-256 in `build.ps1`, and the versions named in the [README](../README.md).
5. Run `cargo update -p cef`, then `cargo update` for the other dependencies. Update the version in `rust-toolchain.toml` when Rust has a new stable version.
6. Run `. .\build.ps1`, the checks of [CONTRIBUTING.md](../CONTRIBUTING.md#checks) and every [Windows check](../qa/README.md). The network and private tab checks matter most: names of Chromium features can change without an error.
7. Compare memory with the [benchmarks](../benchmarks/README.md).
8. Name the engine version in `CHANGELOG.md` and follow [Publish a release](../CONTRIBUTING.md#publish-a-release).

For a dependency alone, run `cargo update -p <crate>`, then steps 6 and 8.

## Update an installed copy

From version 0.1.1, an installed copy finds a published version within a day of use and installs it when Coeur quits. For version 0.1.0 and copies that were not installed: extract the new zip, close Coeur and run `install.cmd`. It checks the files, then replaces the program. Tabs, favourites and site data stay.

## Go back

Turn off **Update automatically** in **Settings > General**, or the newer version comes back. Then run `install.cmd` from the previous zip. Only do it when the new version does not work, because it brings back the vulnerabilities. Copy `%LOCALAPPDATA%\CoeurBrowser` first, with Coeur closed: an older Chromium may not read data written by a newer one.
