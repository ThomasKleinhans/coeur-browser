#requires -Version 5.1
# Installs Coeur Browser for the current Windows user, or removes it. Needs no
# administrator rights. Running it again with a newer version updates the
# program. Browsing data is kept unless -RemoveData is given with -Uninstall.
# Coeur itself runs it with -Update when it quits, to install the version it has
# downloaded beside the program. -Restart then opens the browser again.
param(
    [switch]$Uninstall,
    [switch]$RemoveData,
    [switch]$Update,
    [switch]$Restart,
    [switch]$Quiet,
    [string]$Destination
)
$ErrorActionPreference = 'Stop'
# Started from PowerShell 7, Windows PowerShell inherits a module path it cannot use.
$env:PSModulePath = "$PSHOME\Modules"
$name = 'Coeur Browser'
$list = 'files.sha256'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\CoeurBrowser'
$shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$name.lnk"
$data = Join-Path $env:LOCALAPPDATA 'CoeurBrowser'

# Paths and SHA-256 of the files in a folder, from its list. Any path that could
# lead outside the folder makes the whole list invalid.
function Read-FileList([string]$Folder) {
    $path = Join-Path $Folder $list
    if (!(Test-Path -LiteralPath $path)) { throw "$Folder is not a complete copy of $name." }
    foreach ($line in [IO.File]::ReadAllLines($path)) {
        if ($line -notmatch '^([0-9a-f]{64})  ([\w.-]+(/[\w.-]+)*)$' -or $Matches[2] -match '(^|/)\.+(/|$)') {
            throw "$path is damaged."
        }
        [pscustomobject]@{ Hash = $Matches[1]; Path = $Matches[2].Replace('/', '\') }
    }
}

function Test-Open([string]$Folder) {
    $start = $Folder.TrimEnd('\') + '\'
    [bool](Get-Process -Name coeur_browser -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($start, [StringComparison]::OrdinalIgnoreCase) })
}

# The browser itself, without its other processes or those of AI assistants.
function Test-Browser([string]$Folder) {
    $start = $Folder.TrimEnd('\') + '\'
    [bool](Get-CimInstance Win32_Process -Filter "Name='coeur_browser.exe'" |
        Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($start, [StringComparison]::OrdinalIgnoreCase) -and
            $_.CommandLine -notmatch ' --(type=|assistant)' })
}

function Assert-Closed([string]$Folder) {
    # The idle processes of AI assistants need a moment to end.
    for ($i = 0; $i -lt 20 -and (Test-Open $Folder); $i++) { Start-Sleep -Milliseconds 200 }
    if (Test-Open $Folder) { throw "Close $name first, then try again." }
}

# Downloads of the browser. A link would lead to files of somebody else.
function Remove-Stage {
    $item = Get-Item -LiteralPath $stage -Force -ErrorAction SilentlyContinue
    if ($item -and !$item.LinkType) { Remove-Item -LiteralPath $stage -Recurse -Force }
}

# Removes the installed files only. Anything else in the folder stays.
function Remove-Program([string]$Folder) {
    foreach ($file in @(Read-FileList $Folder)) {
        $path = Join-Path $Folder $file.Path
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
    }
    Remove-Item -LiteralPath (Join-Path $Folder $list) -Force
    $folders = @(Get-ChildItem -LiteralPath $Folder -Directory -Recurse | Sort-Object { $_.FullName.Length } -Descending)
    foreach ($path in @($folders.FullName) + $Folder) {
        if ($path -and !(Get-ChildItem -LiteralPath $path -Force)) { Remove-Item -LiteralPath $path }
    }
}

function Install-Program {
    $source = $PSScriptRoot
    if ($source.TrimEnd('\') -eq $target.TrimEnd('\')) { throw 'Run the setup of the version to install, from its extracted folder.' }
    $files = @(Read-FileList $source)
    Write-Host "Checking $($files.Count) files..."
    foreach ($file in $files) {
        $path = Join-Path $source $file.Path
        if (!(Test-Path -LiteralPath $path) -or (Get-FileHash -LiteralPath $path).Hash -ne $file.Hash) {
            throw "$($file.Path) is missing or damaged. Extract the whole zip again."
        }
    }
    # An update stopped halfway leaves the previous version beside its place.
    if (!(Test-Path -LiteralPath $target) -and (Test-Path -LiteralPath "$target.old")) {
        Move-Item -LiteralPath "$target.old" $target
    }
    $update = Test-Path -LiteralPath $target
    if ($update) {
        if (Get-ChildItem -LiteralPath $target -Force) { Read-FileList $target | Out-Null }
        else { Remove-Item -LiteralPath $target; $update = $false }
    }
    Assert-Closed $target

    # The new version is complete beside the old one before it takes its place.
    $new = "$target.new"
    $old = "$target.old"
    if (Test-Path -LiteralPath $old) { Remove-Program $old }
    if (Test-Path -LiteralPath $new) { Remove-Program $new }
    New-Item -ItemType Directory $new -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $source $list) $new
    foreach ($file in $files) {
        $path = Join-Path $new $file.Path
        New-Item -ItemType Directory (Split-Path $path) -Force | Out-Null
        Copy-Item -LiteralPath (Join-Path $source $file.Path) $path
    }
    if ($update) { Move-Item -LiteralPath $target $old }
    try { Move-Item -LiteralPath $new $target }
    catch {
        if ($update) { Move-Item -LiteralPath $old $target }
        throw
    }

    $exe = Join-Path $target 'coeur_browser.exe'
    New-Item -ItemType Directory (Split-Path $shortcut) -Force | Out-Null
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    $link.TargetPath = $exe
    $link.WorkingDirectory = $target
    $link.Save()

    $command = "`"$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe`" -NoProfile -ExecutionPolicy Bypass -File `"$target\setup.ps1`" -Uninstall -Destination `"$target`""
    $version = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
    $size = (Get-ChildItem -LiteralPath $target -Recurse -File | Measure-Object Length -Sum).Sum
    New-Item $key -Force | Out-Null
    foreach ($entry in @{
            DisplayName = $name; DisplayVersion = $version; Publisher = $name; DisplayIcon = $exe
            InstallLocation = $target; UninstallString = $command; QuietUninstallString = "$command -Quiet"
            URLInfoAbout = 'https://github.com/ThomasKleinhans/coeur-browser'
        }.GetEnumerator()) {
        New-ItemProperty $key -Name $entry.Key -Value $entry.Value -Force | Out-Null
    }
    foreach ($entry in @{ EstimatedSize = [int]($size / 1KB); NoModify = 1; NoRepair = 1 }.GetEnumerator()) {
        New-ItemProperty $key -Name $entry.Key -Value $entry.Value -PropertyType DWord -Force | Out-Null
    }
    Write-Host "$name $version is installed. Open it from the Start menu."
    # Last, because an antivirus can hold a file for a moment. The next update
    # tries again.
    if ($update) {
        try { Remove-Program $old } catch { Write-Host "Some files of the previous version stay in $old for now." }
    }
}

# Installs the version that waits in the stage folder. When the browser is open
# again, or another one of the same program is, the version keeps waiting.
function Install-Update {
    $deadline = (Get-Date).AddSeconds(60)
    while (Test-Open $target) {
        if ((Get-Date) -gt $deadline) { return }
        Start-Sleep -Milliseconds 200
    }
    $plan = Get-Content -Raw -LiteralPath (Join-Path $stage 'update.json') | ConvertFrom-Json
    if ($plan.version -notmatch '^\d+\.\d+\.\d+$' -or $plan.sha256 -notmatch '^[0-9a-f]{64}$') { throw 'The update is not readable.' }
    $package = "coeur-browser-$($plan.version)-windows-x64"
    try {
        $zip = Join-Path $stage "$package.zip"
        # Files can change between the download and this moment.
        if ((Get-FileHash -LiteralPath $zip).Hash -ne $plan.sha256) { throw "$package.zip is damaged." }
        $folder = Join-Path $stage 'new'
        if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
        New-Item -ItemType Directory $folder | Out-Null
        & "$env:SystemRoot\System32\tar.exe" -xf $zip -C $folder
        if ($LASTEXITCODE) { throw "$package.zip cannot be extracted." }
        # Each version installs itself, because its files can differ.
        $shell = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
        $output = & $shell -NoProfile -ExecutionPolicy Bypass -File "$folder\$package\setup.ps1" -Quiet -Destination $target
        if ($LASTEXITCODE) { throw "$output" }
    } catch {
        if (Test-Open $target) { return }
        # The browser reads this, says so and does not try this version again.
        [IO.File]::WriteAllText((Join-Path $stage 'failed.txt'), "$($_.Exception.Message)`r`n")
        throw
    }
    Remove-Stage
}

function Uninstall-Program {
    Assert-Closed $target
    Set-Location $env:SystemRoot
    Remove-Program $target
    Remove-Stage
    if (Test-Path -LiteralPath $shortcut) { Remove-Item -LiteralPath $shortcut }
    if (Test-Path $key) { Remove-Item $key }
    Write-Host "$name is removed."
    if (!(Test-Path -LiteralPath $data)) { return }
    if ($RemoveData) {
        if (!(Test-Path -LiteralPath (Join-Path $data 'Local State'))) { throw "$data does not look like browsing data. It was kept." }
        Remove-Item -LiteralPath $data -Recurse -Force
        Write-Host 'Your tabs, favourites, history and site data are deleted.'
    } else {
        Write-Host "Your tabs, favourites and site data are kept in $data"
        Write-Host 'Delete that folder to remove them too.'
    }
}

$failed = $false
# Idle processes of AI assistants end while this is raised (src/assistant/signal.rs).
$release = New-Object Threading.EventWaitHandle $false, 'ManualReset', 'Local\CoeurBrowser.Update'
$release.Set() | Out-Null
try {
    if ($Update -and $Uninstall) { throw '-Update and -Uninstall exclude each other.' }
    if ($RemoveData -and !$Uninstall) { throw '-RemoveData only works with -Uninstall.' }
    $target = if ($Destination) { $Destination } else { Join-Path $env:LOCALAPPDATA "Programs\$name" }
    if (![IO.Path]::IsPathRooted($target)) { throw 'The destination must be a full path.' }
    $target = [IO.Path]::GetFullPath($target).TrimEnd('\')
    $stage = "$target.update"
    if ($Uninstall) { Uninstall-Program }
    elseif ($Update) { Install-Update }
    else { Install-Program }
} catch {
    $failed = $true
    Write-Host $_.Exception.Message -ForegroundColor Red
} finally {
    $release.Reset() | Out-Null
    $release.Dispose()
}
# Whatever happened, the person who asked for a restart gets a browser.
if ($Update -and $Restart -and !(Test-Browser $target)) {
    Start-Process -FilePath (Join-Path $target 'coeur_browser.exe') -WorkingDirectory $target
}
if (!$Quiet) { Read-Host 'Press Enter to close' | Out-Null }
if ($failed) { exit 1 }
