#requires -Version 5.1
<#
Builds the engine of Coeur: CEF with the video and audio decoders of Windows.
See README.md for what it needs. Run it again after a failure: it continues.
#>
param(
    # A short path on a disk with 200 GB free.
    [Parameter(Mandatory)][string]$Folder,
    # 0 chooses for this PC: each job can take 3 GB of memory.
    [int]$Jobs = 0,
    # Keep the sources that are already in the folder.
    [switch]$NoSync
)
$ErrorActionPreference = 'Stop'
# The version to build. The commit belongs to that branch of CEF.
$branch = '8195'
$commit = '2ac1e63c9'

function Invoke-Step([string]$What, [scriptblock]$Command) {
    Write-Host "== $What"
    & $Command
    if ($LASTEXITCODE) { throw "$What failed." }
}

if (!$Jobs) {
    $memory = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB
    $Jobs = [Math]::Max(1, [Math]::Min([Environment]::ProcessorCount - 4, [Math]::Floor($memory / 3)))
}
$Folder = (New-Item -ItemType Directory -Force $Folder).FullName
$source = "$Folder\chromium\src"
$patch = "$PSScriptRoot\windows-decoders.patch"
$output = 'out\Release_GN_x64'
$env:GN_DEFINES = (Get-Content "$PSScriptRoot\args.txt") -join ' '
$env:GN_OUT_CONFIGS = 'Release_GN_x64'
$env:DEPOT_TOOLS_WIN_TOOLCHAIN = '0'
$env:PYTHONUTF8 = '1'
# The build uses every spare moment of the processor, and gives way to the rest.
[Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'Idle'

if (!$NoSync) {
    $sync = "$Folder\automate-git.py"
    Invoke-Step 'Download of the CEF tools' {
        curl.exe --fail --location --retry 2 "https://raw.githubusercontent.com/chromiumembedded/cef/$branch/tools/automate/automate-git.py" -o $sync
    }
    if (Test-Path "$source\.git") {
        $ours = Select-String '^\+\+\+ b/(media/.+)$' $patch | ForEach-Object { $_.Matches[0].Groups[1].Value }
        git -C $source checkout -- $ours
        git -C "$source\third_party\ffmpeg" checkout -- .
    }
    Invoke-Step 'Download of the sources' {
        python $sync "--download-dir=$Folder" "--branch=$branch" "--checkout=$commit" --no-chromium-history --with-pgo-profiles --x64-build --no-debug-build --no-build --no-distrib
    }
}
$env:PATH = "$Folder\depot_tools;$env:PATH"
Push-Location $source
try {
    # Windows PowerShell stops on the message that git writes here.
    cmd /c "git apply --reverse --check `"$patch`" 2>nul"
    if ($LASTEXITCODE) { Invoke-Step 'Patch' { git apply $patch } }
    Push-Location cef
    try { Invoke-Step 'Configuration' { cmd /c .\cef_create_projects.bat } } finally { Pop-Location }
    Invoke-Step 'Build' { cmd /c "autoninja.bat -j $Jobs -C $output libcef bootstrap bootstrapc" }
    Remove-Item "$Folder\package" -Recurse -Force -ErrorAction Ignore
    Invoke-Step 'Package' {
        python cef\tools\make_distrib.py "--output-dir=$Folder\package" --ninja-build --x64-build --minimal --allow-partial --no-symbols --no-docs --no-archive
    }
} finally { Pop-Location }

$built = Get-ChildItem "$Folder\package" -Directory -Filter 'cef_binary_*_minimal' | Select-Object -First 1
if (!$built) { throw 'The package is missing.' }
Invoke-Step 'Check' { python "$PSScriptRoot\check.py" "$($built.FullName)\Release\libcef.dll" }
# cef_binary_160.1.0+g2ac1e63+chromium-160.0.8195.19_windows64_minimal
$null = $built.Name -match '^cef_binary_([\d.]+)\+.+\+chromium-([\d.]+)_'
$archive = "$Folder\package\coeur-cef-$($Matches[1])-chromium-$($Matches[2])_windows64.tar.xz"
Invoke-Step 'Archive' { & "$env:SystemRoot\System32\tar.exe" -cJf $archive --options 'xz:threads=0' -C "$Folder\package" $built.Name }
Write-Host "Built $archive"
Write-Host "SHA-256 $((Get-FileHash $archive).Hash)"
