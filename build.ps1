#requires -Version 5.1
# Run from the project root. Dot-source to retain the CEF paths for cargo test.
$ErrorActionPreference = 'Stop'
if ((Get-Location).Path -ne $PSScriptRoot) { throw 'Run build.ps1 from the repository root.' }
$archive = 'target/cef.tar.bz2'
$sha256 = '023833365C59078555FC083642083DFDD047213BC91F2FBF54074089BFC3E9AF'
$url = 'https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_windows64_minimal.tar.bz2'
$cef = Join-Path $PSScriptRoot 'target/cef'
$out = Join-Path $PSScriptRoot 'target/release'
New-Item -ItemType Directory -Force $cef, $out | Out-Null
if (!(Test-Path $archive) -or (Get-FileHash $archive).Hash -ne $sha256) {
    curl.exe --fail --location --retry 2 $url -o $archive
    if ($LASTEXITCODE -or (Get-FileHash $archive).Hash -ne $sha256) {
        throw 'CEF download or SHA-256 verification failed.'
    }
}
if (!(Test-Path "$cef/$sha256.ready")) {
    tar.exe -xf $archive -C $cef --strip-components 1
    if ($LASTEXITCODE) { throw 'CEF extraction failed.' }
    New-Item -ItemType File "$cef/$sha256.ready" | Out-Null
}
$env:LIB = "$cef\Release;$env:LIB"
$env:PATH = "$cef\Release;$env:PATH"
# The same source and tools give the same program, whoever builds it: no symbol
# file, and neutral names instead of the local folders.
$cargoHome = if ($env:CARGO_HOME) { [IO.Path]::GetFullPath($env:CARGO_HOME) } else { "$env:USERPROFILE\.cargo" }
$flags = '-Clink-arg=/DEBUG:NONE'
if ("$cargoHome$PSScriptRoot" -match '\s') { Write-Warning 'A build folder has a space in its path: the program will contain local paths.' }
else { $flags += " --remap-path-prefix=$PSScriptRoot=coeur --remap-path-prefix=$cargoHome=cargo" }
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $flags
cargo build --locked --release
if ($LASTEXITCODE) { throw 'Release build failed.' }
Copy-Item "$cef/Release/bootstrap.exe" "$out/coeur_browser.exe" -Force
& "$PSScriptRoot/tools/brand-exe.ps1" -Exe "$out/coeur_browser.exe"
Copy-Item "$cef/Release/*.dll","$cef/Release/*.bin","$cef/Release/*.json","$cef/LICENSE.txt","$cef/CREDITS.html" $out -Force
Copy-Item "$PSScriptRoot/LICENSE" "$out/COEUR_BROWSER_LICENSE.txt" -Force
Copy-Item "$cef/Resources/*" $out -Recurse -Force
Write-Host "Built $out/coeur_browser.exe"
