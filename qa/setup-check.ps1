#requires -Version 5.1
# Installs the packaged zip, launches it, updates it and removes it. Run after
# tools/package.ps1. The folders of the user are replaced by temporary ones, so
# only the entry in the list of installed apps is real, and it is removed.
$ErrorActionPreference = 'Stop'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\CoeurBrowser'
if (Test-Path $key) { throw 'Coeur Browser is installed for this user. This check would replace its entry.' }
$zip = @(Get-ChildItem "$PSScriptRoot/../target/package/coeur-browser-*.zip")
if ($zip.Count -ne 1) { throw 'Run tools/package.ps1 first.' }
$zip = $zip[0].FullName
$expected = (Get-Content -LiteralPath "$zip.sha256").Split(' ')[0]
if ((Get-FileHash -LiteralPath $zip).Hash -ne $expected) { throw 'Wrong checksum for the zip' }

# A space and an accent, as in many user names.
$root = Join-Path ([IO.Path]::GetTempPath()) "coeur setup $([char]0xE9) $([guid]::NewGuid())"
$saved = @{ LOCALAPPDATA = $env:LOCALAPPDATA; APPDATA = $env:APPDATA; PATH = $env:PATH }
$shell = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
New-Item -ItemType Directory "$root/local", "$root/roaming", "$root/download" | Out-Null

function Assert([bool]$Condition, [string]$What) {
    if (!$Condition) { throw "FAIL $What" }
    "PASS $What"
}
function Setup([string]$Folder, [string[]]$Options) {
    & $shell -NoProfile -ExecutionPolicy Bypass -File "$Folder\setup.ps1" -Quiet @Options | Out-Host
    $LASTEXITCODE -eq 0
}

try {
    & "$env:SystemRoot/System32/tar.exe" -xf $zip -C "$root/download"
    if ($LASTEXITCODE) { throw 'The zip cannot be extracted' }
    $download = (Get-ChildItem "$root/download").FullName
    $env:LOCALAPPDATA = "$root\local"
    $env:APPDATA = "$root\roaming"
    # Nothing from the build tools may be needed.
    $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot;$env:SystemRoot\System32\Wbem"
    $target = "$root\local\Programs\Coeur Browser"
    $data = "$root\local\CoeurBrowser"
    $link = "$root\roaming\Microsoft\Windows\Start Menu\Programs\Coeur Browser.lnk"

    # As a double click on install.cmd would do.
    & "$env:SystemRoot\System32\cmd.exe" /d /c "`"$download\install.cmd`" -Quiet" | Out-Host
    Assert ($LASTEXITCODE -eq 0) 'install'
    $entry = Get-ItemProperty $key
    Assert ($entry.InstallLocation -eq $target -and $entry.DisplayVersion -match '^\d+\.\d+\.\d+$') 'listed in the installed apps'
    Assert ((New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -eq "$target\coeur_browser.exe") 'Start menu shortcut'

    & "$PSScriptRoot/sandbox.ps1" -Exe "$target\coeur_browser.exe"
    # The default data folder, then its survival.
    $env:COEUR_BROWSER_URL = 'http://127.0.0.1:1/'
    $browser = Start-Process "$target\coeur_browser.exe" -PassThru
    $deadline = (Get-Date).AddSeconds(60)
    do { Start-Sleep 1; $browser.Refresh() } until ($browser.MainWindowHandle -ne 0 -or $browser.HasExited -or (Get-Date) -gt $deadline)
    Start-Sleep 4
    $browser.Refresh()
    Assert (!(Setup $download @())) 'no update while the browser is open'
    Assert (!(Setup $target @('-Uninstall'))) 'no removal while the browser is open'
    Assert ($browser.CloseMainWindow() -and $browser.WaitForExit(15000)) 'normal exit'
    Start-Sleep 1
    Assert (Test-Path "$data\tabs.dat") 'default data folder'
    $tabs = (Get-FileHash "$data\tabs.dat").Hash

    [IO.File]::WriteAllText("$target\mine.txt", 'kept')
    Assert (Setup $download @()) 'update over an installed version'
    Assert (!(Test-Path "$target.new") -and (Test-Path "$target.old\mine.txt") -and !(Test-Path "$target.old\libcef.dll")) 'the previous version is removed, not files of the user'
    Remove-Item "$target.old\mine.txt"
    Remove-Item "$target.old"
    Assert ((Get-FileHash "$data\tabs.dat").Hash -eq $tabs) 'the update keeps the data'

    # What the browser does when it quits with a new version downloaded.
    $stage = "$target.update"
    $plan = Get-Content -Raw "$(Split-Path $zip)/coeur-browser-update.json" | ConvertFrom-Json
    Assert ($plan.sha256 -eq $expected -and $plan.size -eq (Get-Item -LiteralPath $zip).Length) 'the update file describes the zip'
    New-Item -ItemType Directory $stage | Out-Null
    Copy-Item -LiteralPath $zip, "$(Split-Path $zip)/coeur-browser-update.json" $stage
    Rename-Item "$stage\coeur-browser-update.json" 'update.json'
    $before = (Get-Item -LiteralPath $target).CreationTimeUtc
    # An AI assistant keeps this process, which must not hold the files back.
    $start = [Diagnostics.ProcessStartInfo]::new("$target\coeur_browser.exe", '--assistant')
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $idle = [Diagnostics.Process]::Start($start)
    Start-Sleep 1
    Assert (!$idle.HasExited) 'an assistant is connected'
    $watch = [Diagnostics.Stopwatch]::StartNew()
    Assert (Setup $target @('-Update', '-Destination', $target)) "update by the installed setup, in $([int]$watch.Elapsed.TotalSeconds) s"
    Assert ($idle.HasExited) 'the idle process of the assistant gave way'
    Assert ((Get-Item -LiteralPath $target).CreationTimeUtc -gt $before -and (Test-Path "$target\coeur_browser.exe")) 'the program was replaced'
    Assert (!(Test-Path $stage) -and !(Test-Path "$target.old") -and !(Test-Path "$target.new")) 'nothing is left beside it'
    Assert ((Get-FileHash "$data\tabs.dat").Hash -eq $tabs) 'this update keeps the data too'
    New-Item -ItemType Directory $stage | Out-Null
    [IO.File]::WriteAllText("$stage\update.json", "{`"version`":`"9.9.9`",`"sha256`":`"$expected`",`"size`":1}")
    [IO.File]::WriteAllText("$stage\coeur-browser-9.9.9-windows-x64.zip", 'x')
    Assert (!(Setup $target @('-Update', '-Destination', $target))) 'a damaged update is refused'
    Assert ((Test-Path "$stage\failed.txt") -and (Test-Path "$target\coeur_browser.exe")) 'and noted, with the program in place'

    Add-Content "$download\resources.pak" 'x'
    Assert (!(Setup $download @())) 'a damaged download is refused'
    Assert (Test-Path "$target\coeur_browser.exe") 'and the installed version stays'

    # The command that Windows runs from the list of installed apps.
    if ($entry.QuietUninstallString -notmatch '^"([^"]+)" (.+)$') { throw 'Unreadable uninstall command' }
    $start = [Diagnostics.ProcessStartInfo]::new($Matches[1], $Matches[2])
    $start.UseShellExecute = $false
    $uninstall = [Diagnostics.Process]::Start($start)
    Assert ($uninstall.WaitForExit(60000) -and $uninstall.ExitCode -eq 0) 'uninstall'
    Assert (!(Test-Path $target) -and !(Test-Path $stage) -and !(Test-Path $link) -and !(Test-Path $key)) 'the program, shortcut and entry are gone'
    Assert ((Get-FileHash "$data\tabs.dat").Hash -eq $tabs) 'uninstalling keeps the data'
} finally {
    foreach ($name in $saved.Keys) { Set-Item "env:$name" $saved[$name] }
    Remove-Item env:COEUR_BROWSER_URL -ErrorAction SilentlyContinue
    if (Test-Path $key) { Remove-Item $key }
    Start-Sleep 1
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}
# The refused download left exit code 1, which GitHub Actions would report.
exit 0
