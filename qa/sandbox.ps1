# Windows x64, run after staging the release build.
param([string]$Exe = "$PSScriptRoot/../target/release/coeur_browser.exe")
$ErrorActionPreference = 'Stop'
if (-not ('RendererToken' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.Principal;
public static class RendererToken {
    [DllImport("kernel32.dll", SetLastError=true)] static extern IntPtr OpenProcess(int access, bool inherit, int id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("advapi32.dll", SetLastError=true)] static extern bool OpenProcessToken(IntPtr p, int access, out IntPtr token);
    [DllImport("advapi32.dll")] static extern bool IsTokenRestricted(IntPtr token);
    [DllImport("advapi32.dll", SetLastError=true)] static extern bool GetTokenInformation(IntPtr t, int kind, IntPtr data, int length, out int used);
    public static string Check(int id) {
        IntPtr process = OpenProcess(0x1000, false, id); // QUERY_LIMITED_INFORMATION
        if (process == IntPtr.Zero) throw new Win32Exception();
        IntPtr token = IntPtr.Zero;
        IntPtr buffer = Marshal.AllocHGlobal(256);
        try {
            int used;
            if (!OpenProcessToken(process, 8, out token) || // TOKEN_QUERY
                !GetTokenInformation(token, 25, buffer, 256, out used)) // TokenIntegrityLevel
                throw new Win32Exception();
            string sid = new SecurityIdentifier(Marshal.ReadIntPtr(buffer)).Value;
            bool restricted = IsTokenRestricted(token);
            string evidence = "renderer PID " + id + " integrity " + sid + " restricted " + restricted;
            if (!restricted || (sid != "S-1-16-0" && sid != "S-1-16-4096"))
                throw new InvalidOperationException(evidence);
            return evidence;
        } finally {
            Marshal.FreeHGlobal(buffer);
            if (token != IntPtr.Zero) CloseHandle(token);
            CloseHandle(process);
        }
    }
}
'@
}
$start = [Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Exe).Path)
$start.UseShellExecute = $false
$tempRoot = (Resolve-Path ([IO.Path]::GetTempPath())).Path
$profileDir = Join-Path $tempRoot ("coeur-browser-check-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $profileDir | Out-Null
$start.EnvironmentVariables['COEUR_BROWSER_PROFILE'] = $profileDir
# Chromium blocks port 1, so this exercises an error page without a server.
$start.EnvironmentVariables['COEUR_BROWSER_URL'] = 'http://127.0.0.1:1/'
$browser = [Diagnostics.Process]::Start($start)
try {
    # The first launch of new files can be slow, on a CI machine above all.
    $deadline = (Get-Date).AddSeconds(60)
    do {
        Start-Sleep -Milliseconds 500
        $browser.Refresh()
        $ready = $browser.HasExited -or ($browser.MainWindowHandle -ne 0 -and
            (Get-CimInstance Win32_Process -Filter "ParentProcessId=$($browser.Id) AND CommandLine LIKE '%--type=renderer%'"))
    } until ($ready -or (Get-Date) -gt $deadline)
    if (!$ready) { throw 'No window or renderer after 60 seconds' }
    Start-Sleep -Seconds 2
    if ($browser.HasExited) { throw "Early exit $($browser.ExitCode)" }
    $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($browser.Id) AND Name='coeur_browser.exe'")
    $count = 0
    $checked = 0
    foreach ($child in $children) {
        if (!$child.CommandLine) {
            if (!(Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue)) {
                "PID $($child.ProcessId) exited during enumeration"
                continue
            }
            throw "Unreadable command line for PID $($child.ProcessId)"
        }
        if ($child.CommandLine -match '--(no-sandbox|disable-gpu-sandbox|disable-web-security|single-process|ignore-certificate-errors)\b') {
            throw "Child PID $($child.ProcessId) has $($Matches[0])"
        }
        $checked++
        if ($child.CommandLine -match '--type=renderer\b') {
            [RendererToken]::Check($child.ProcessId)
            $count++
        }
    }
    if (!$count) { throw 'No renderer observed' }
    "Checked $checked child command lines"
} finally {
    $browser.Refresh()
    if (!$browser.HasExited) {
        $sent = $browser.CloseMainWindow()
        if (!$sent -or !$browser.WaitForExit(15000)) { throw "Close failed, PID $($browser.Id), window $($browser.MainWindowHandle), request sent $sent" }
    }
    if ($browser.ExitCode -ne 0) { throw "Exit $($browser.ExitCode)" }
    Start-Sleep -Seconds 1
    if (Get-CimInstance Win32_Process -Filter "ParentProcessId=$($browser.Id) AND Name='coeur_browser.exe'") { throw 'Remaining child processes' }
    'Browser exited normally, no remaining direct browser children'
    $created = Get-Item -LiteralPath $profileDir
    if ($created.FullName -eq $profileDir -and !$created.LinkType -and $created.Parent.FullName -eq $tempRoot.TrimEnd('\')) {
        Remove-Item -LiteralPath $created.FullName -Recurse -Force
    }
}
