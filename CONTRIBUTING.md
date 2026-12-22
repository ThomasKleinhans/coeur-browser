# Contributing

These steps apply to every change, whoever or whatever writes it. Everything in the repository is in English.

## Make a change

1. Start from an up-to-date `main` and create a branch named after the goal, such as `feature/downloads` or `fix/tab-close`.

   ```powershell
   git switch main
   git pull --ff-only
   git switch -c feature/downloads
   ```

2. Keep the branch to one goal. Add or update tests for the behaviour you change.
3. Describe what users will notice under `## Unreleased` at the top of [CHANGELOG.md](CHANGELOG.md). Create that section if it is missing. Leave the version number alone.
4. Update the [README](README.md) when usage, settings or limits change. Record a lasting technical decision in `docs/adr/`.
5. Run the checks below, then commit and push the branch.
6. Open a pull request to `main` and fill in the template. Merge it once CI is green.

## Checks

Set up the tools listed in the [README](README.md#build-and-run), then run from the repository root. Dot-sourcing `build.ps1` first gives the later commands the CEF paths.

```powershell
. .\build.ps1
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace
.\qa\sandbox.ps1
.\tools\package.ps1
.\qa\setup-check.ps1
```

[CI](.github/workflows/ci.yml) runs the same checks on every pull request and every push to `main`. For changes to tabs, workspaces, windows or startup, also run the matching [Windows checks](qa/README.md): CI does not cover them. For performance changes, compare before and after with the [benchmarks](benchmarks/README.md).

If CI fails, read the failed step, fix the cause on the same branch and push again. Do not skip or weaken a check to make it pass.

## Rules

- Commit under your own Git identity, with a short message that says what changes. Leave out tool signatures and generated co-author lines.
- Never commit secrets, personal data, browsing profiles, build output, or recorded results and captures.
- Never weaken the Chromium sandbox, site isolation or certificate checks.
- Limit `unsafe` to the necessary boundaries and explain each use with a `SAFETY` comment.
- New dependencies must have a license compatible with GPL-3.0. Update the CEF crate, SDK address, hash and bootstrap together, as described in [security updates](docs/security-updates.md).
- The project is licensed under the [GPL version 3](LICENSE). Before sending a first contribution, open an issue so the terms for outside contributions can be agreed.

## Publish a release

Merging a pull request does not publish a version. The maintainer decides when to release:

1. Run `python tools/check-updates.py` and deal with what it reports. On a branch, refresh the filter lists with `python tools/update-filters.py`, set `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and rename `## Unreleased` to `## <version>` in `CHANGELOG.md`. Merge it through a pull request.
2. Wait for CI to pass on `main`, then push the matching tag:

   ```powershell
   git switch main
   git pull --ff-only
   git tag v<version>
   git push origin v<version>
   ```

3. The [release workflow](.github/workflows/release.yml) runs the checks again and publishes the zip, its SHA-256 checksum, `coeur-browser-update.json` and the changelog section on the [releases page](https://github.com/ThomasKleinhans/coeur-browser/releases). Installed copies of Coeur take the latest release within a day of use, so publish only what everybody should get.

If the workflow fails before the release exists, fix the cause on `main`, then delete the tag and push it again. Once a release is published, never move its tag. Publish a new version instead.
