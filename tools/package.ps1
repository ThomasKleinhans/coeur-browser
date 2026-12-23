#requires -Version 5.1
# Packs the staged release build into target/package. Run build.ps1 first.
param([string]$Tag)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$release = Join-Path $root 'target/release'
$package = Join-Path $root 'target/package'

if ((Get-Content -Raw "$root/Cargo.toml") -notmatch '(?m)^version = "([^"]+)"') { throw 'No version in Cargo.toml.' }
$version = $Matches[1]
if ($Tag -and $Tag -ne "v$version") { throw "Tag $Tag does not match version $version in Cargo.toml." }

# The release notes are the section of this version in the changelog.
$changelog = [IO.File]::ReadAllText("$root/CHANGELOG.md")
$section = [regex]::Match($changelog, "(?ms)^## $([regex]::Escape($version))\r?\n(.*?)(?=^## |\z)")
if (!$section.Success -or !$section.Groups[1].Value.Trim()) { throw "No section for $version in CHANGELOG.md." }

if (Test-Path $package) { Remove-Item -LiteralPath $package -Recurse -Force }
$name = "coeur-browser-$version-windows-x64"
$folder = Join-Path $package $name
New-Item -ItemType Directory $folder | Out-Null

# List the files explicitly: target/release also holds intermediate build output.
$files = @('coeur_browser.exe', 'coeur_browser.dll', 'COEUR_BROWSER_LICENSE.txt', 'LICENSE.txt', 'CREDITS.html')
$files += (Get-ChildItem "$root/target/cef/Release/*" -Include *.dll, *.bin, *.json).Name
$files += (Get-ChildItem "$root/target/cef/Resources").Name
foreach ($file in $files) { Copy-Item (Join-Path $release $file) $folder -Recurse }
# Coeur speaks English, and CEF opens no other language on its own.
Get-ChildItem "$folder/locales" -Exclude 'en-US*.pak' | Remove-Item
if (!(Test-Path "$folder/locales/en-US.pak")) { throw 'The English texts of CEF are missing.' }
Copy-Item "$PSScriptRoot/setup.ps1", "$PSScriptRoot/install.cmd" $folder

# The setup checks this list before it installs, and removes only these files.
$prefix = (Resolve-Path $folder).Path.Length + 1
$paths = [string[]](Get-ChildItem $folder -Recurse -File | ForEach-Object { $_.FullName.Substring($prefix).Replace('\', '/') })
[Array]::Sort($paths, [StringComparer]::Ordinal)
$sums = foreach ($path in $paths) { "$((Get-FileHash -LiteralPath "$folder/$path").Hash.ToLowerInvariant())  $path" }
[IO.File]::WriteAllText("$folder/files.sha256", ($sums -join "`n") + "`n")

$zip = Join-Path $package "$name.zip"
& "$env:SystemRoot/System32/tar.exe" -a -cf $zip -C $package $name
if ($LASTEXITCODE) { throw 'Packaging failed.' }
$hash = (Get-FileHash $zip).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$zip.sha256", "$hash  $name.zip`n")

# Installed copies read this file to find a new version.
$size = (Get-Item -LiteralPath $zip).Length
[IO.File]::WriteAllText("$package/coeur-browser-update.json", "{`"version`":`"$version`",`"sha256`":`"$hash`",`"size`":$size}`n")

$notes = @"
$($section.Groups[1].Value.Trim())

## Install

Download ``$name.zip``, extract the whole folder and run ``install.cmd``. It needs no administrator rights, and also updates an earlier installation. You can run ``coeur_browser.exe`` without installing it too. Requires Windows 11 x64. The program is not signed yet, so Windows may show a warning at first launch.
"@
[IO.File]::WriteAllText("$package/notes.md", $notes)
Write-Host "Packaged $zip"
