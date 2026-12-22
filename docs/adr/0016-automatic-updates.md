# 0016 · Automatic updates

An old browser is a dangerous one, and v0.1.0 relied on people to notice a new version. The installed copy now updates itself, with nothing that stays running while Coeur is closed.

## How it works

1. **Look.** One minute after the start, then once a day, Coeur reads `coeur-browser-update.json` from the latest GitHub release: version, SHA-256 and size of the zip. This is a file of the release, not the GitHub API, which limits requests per address. A failure is tried again after an hour.
2. **Download.** The zip goes to `Coeur Browser.update`, beside the program. An interrupted download continues where it stopped, also after a restart. The version counts as ready only when size and SHA-256 match.
3. **Install.** When Coeur quits, it starts the installed `setup.ps1` without a window. The script waits for the last process, checks the zip again, extracts it and runs the setup of the new version, the one people run by hand. The new files are complete before they take the place of the old ones. It took about five seconds here, then everything ends.

**Restart to update** does the same at once and opens the browser again. If Coeur is opened during an installation, the files are in use, nothing changes, and the version waits for the next exit. If an installation fails, the present version stays, and the settings say so and link to GitHub. That version is not tried again. A later one is.

## Choices

- **Chromium's network code does the requests.** It follows the proxy and certificate rules of the browser and adds no dependency. The requests carry no cookie of the profile and stay out of the cache. A file thread writes the data, so the interface never waits. The background thread did not work: Chromium holds it back until a first page has loaded.
- **No service, scheduled task or resident process.** The clock is read in the existing two-second tick. A computer where Coeur is never opened stays on its version.
- **Only the installed copy updates itself.** A folder extracted by hand may be anywhere and may be shared. It only says that a new version exists.
- **On by default, with one switch.** When it is off, nothing is asked, downloaded or installed unless a button is pressed.
- **Never backwards.** Only a higher version is accepted, and the addresses are built from the version number, never read from the file.
- **Checks stay quiet.** With `COEUR_BROWSER_URL`, nothing is looked for. Another server than GitHub is possible in the `tab-smoke` build only.

## What this protects from, and what it does not

- A damaged or incomplete file is refused, twice. HTTPS protects the exchange with GitHub.
- **The release is not signed.** Whoever controls the GitHub account or the release workflow can publish a version that every installed copy takes. A signature made on another machine would prevent it, but needs a key to keep safe. That is a decision for the owner, before wider use.
- GitHub sees the address of the computer and the Chromium version once a day, as for any visit.
- Files downloaded this way do not carry the Windows mark for downloaded files, so Windows does not warn again about the unsigned program.
- The old folder is renamed, then the new one. If the power fails between the two, the program is missing until `install.cmd` is run again. The data is not touched.
- A program of the same Windows account could change the waiting files, but it could change the installed program just as well.

## Tested

`qa/update-check.py`: a cut download, a damaged file, quitting halfway, installation on exit, restart. `qa/setup-check.ps1`, also on GitHub Actions: installation by the installed script and refusal of a damaged zip. The request to the real GitHub, with its redirects, was tried by hand. The first complete update from GitHub can only happen with the version after 0.1.1.
