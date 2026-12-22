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

    Add-Content "$download\resources.pak" 'x'
    Assert (!(Setup $download @())) 'a damaged download is refused'
    Assert (Test-Path "$target\coeur_browser.exe") 'and the installed version stays'

    # The command that Windows runs from the list of installed apps.
    if ($entry.QuietUninstallString -notmatch '^"([^"]+)" (.+)$') { throw 'Unreadable uninstall command' }
    $start = [Diagnostics.ProcessStartInfo]::new($Matches[1], $Matches[2])
    $start.UseShellExecute = $false
    $uninstall = [Diagnostics.Process]::Start($start)
    Assert ($uninstall.WaitForExit(60000) -and $uninstall.ExitCode -eq 0) 'uninstall'
    Assert (!(Test-Path $target) -and !(Test-Path $link) -and !(Test-Path $key)) 'the program, shortcut and entry are gone'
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
