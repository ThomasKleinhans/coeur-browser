#requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateSet('Smoke', 'Benchmark', 'Tabs')][string]$Mode = 'Smoke',
    [ValidateRange(1, 100)][int]$Runs = 3,
    [ValidateRange(1, 120)][int]$SettleSeconds = 5,
    [ValidateRange(1, 600)][int]$MeasureSeconds = 10
)

$ErrorActionPreference = 'Stop'
if (-not [IO.Path]::IsPathRooted($Exe)) { throw '-Exe must be an absolute path.' }
$exePath = (Get-Item -LiteralPath $Exe).FullName
$fixture = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'fixture.html')

# Tool Help works without CIM access and includes subprocesses with different executable names.
if (-not ('BrowserQa.ProcessTree' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace BrowserQa {
    public static class ProcessTree {
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct Entry {
            public uint Size, Usage, Id;
            public UIntPtr Heap;
            public uint Module, Threads, Parent;
            public int Priority;
            public uint Flags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
            public string Image;
        }

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern SafeFileHandle CreateToolhelp32Snapshot(uint flags, uint pid);
        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool Process32FirstW(SafeFileHandle snapshot, ref Entry entry);
        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool Process32NextW(SafeFileHandle snapshot, ref Entry entry);

        public static Dictionary<int, int> Parents() {
            using (var snapshot = CreateToolhelp32Snapshot(2, 0)) {
                if (snapshot.IsInvalid) throw new Win32Exception();
                var parents = new Dictionary<int, int>();
                var entry = new Entry { Size = (uint)Marshal.SizeOf(typeof(Entry)) };
                if (!Process32FirstW(snapshot, ref entry)) throw new Win32Exception();
                do {
                    parents[(int)entry.Id] = (int)entry.Parent;
                } while (Process32NextW(snapshot, ref entry));
                if (Marshal.GetLastWin32Error() != 18) throw new Win32Exception();
                return parents;
            }
        }
    }
}
'@
}

function Get-BrowserProcesses($Root, [hashtable]$Seen) {
    $treePids = [Collections.Generic.HashSet[int]]::new()
    if (-not $Root.HasExited) { [void]$treePids.Add($Root.Id) }
    foreach ($entry in $Seen.GetEnumerator()) {
        $process = Get-Process -Id $entry.Key -ErrorAction SilentlyContinue
        if (-not $process) { continue }
        try {
            if ($process.StartTime.Ticks -eq $entry.Value) { [void]$treePids.Add($process.Id) }
        } catch {
            if (-not $process.HasExited) { throw }
        } finally {
            $process.Dispose()
        }
    }

    $parents = [BrowserQa.ProcessTree]::Parents()
    # Windows retains the original parent ID after its exit. Avoid following that
    # ID if a new process already owns it.
    $allowExitedRoot = -not $parents.ContainsKey($Root.Id)
    do {
        $before = $treePids.Count
        foreach ($entry in $parents.GetEnumerator()) {
            if ($treePids.Contains($entry.Value) -or ($allowExitedRoot -and $entry.Value -eq $Root.Id)) {
                [void]$treePids.Add($entry.Key)
            }
        }
    } while ($treePids.Count -gt $before)
    foreach ($processId in $treePids) {
        $process = Get-Process -Id $processId -ErrorAction SilentlyContinue
        if (-not $process) { continue }
        try {
            $started = $process.StartTime
            if ($started -lt $Root.StartTime) { continue }
            $Seen[$processId] = $started.Ticks
            [pscustomobject]@{
                Id = $processId
                Key = "$processId/$($started.Ticks)"
                Image = $process.ProcessName
                PrivateBytes = $process.PrivateMemorySize64
                CpuSeconds = $process.TotalProcessorTime.TotalSeconds
            }
        } catch {
            if (-not $process.HasExited) { throw }
        } finally {
            $process.Dispose()
        }
    }
}

function Stop-BrowserProcesses($Root, [hashtable]$Seen) {
    # Restrict fallback cleanup to verified instances of this run's processes.
    try {
        foreach ($entry in @(Get-BrowserProcesses $Root $Seen)) {
            $process = Get-Process -Id $entry.Id -ErrorAction SilentlyContinue
            if (-not $process) { continue }
            try {
                if ($process.StartTime.Ticks -eq $Seen[$entry.Id]) {
                    $process.Kill()
                    if (-not $process.WaitForExit(3000)) {
                        Write-Warning "Cleanup timed out for PID $($entry.Id)."
                    }
                }
            } catch {
                if (-not $process.HasExited) { Write-Warning "Cleanup failed for PID $($entry.Id)." }
            } finally {
                $process.Dispose()
            }
        }
    } catch {
        Write-Warning 'Could not enumerate the process tree for cleanup.'
    } finally {
        $Root.Dispose()
    }
}

function Receive-FixtureRequest($Listener, [string]$Token) {
    $rendered = 0
    # Chromium can open speculative connections that send no headers. Keep
    # their total read budget below the interval between UI checkpoints.
    $passTimer = [Diagnostics.Stopwatch]::StartNew()
    for ($i = 0; $i -lt 4 -and $Listener.Pending() -and $passTimer.ElapsedMilliseconds -lt 100; $i++) {
        $client = $Listener.AcceptTcpClient()
        try {
            $client.ReceiveTimeout = 100
            $client.SendTimeout = 500
            $stream = $client.GetStream()
            $buffer = [byte[]]::new(16384)
            $count = 0
            $timer = [Diagnostics.Stopwatch]::StartNew()
            $headers = ''
            while ($count -lt $buffer.Length -and $timer.ElapsedMilliseconds -lt 100) {
                $n = $stream.Read($buffer, $count, $buffer.Length - $count)
                if (!$n) { break }
                $count += $n
                $headers = [Text.Encoding]::ASCII.GetString($buffer, 0, $count)
                if ($headers.Contains("`r`n`r`n")) { break }
            }
            if (!$headers.Contains("`r`n`r`n")) { continue }
            $request = $headers.Split("`r")[0]
            if ($request -like "GET /$Token HTTP/*" -or $request -like "GET /$Token/second HTTP/*") {
                $status = '200 OK'
                $body = $fixture.Replace('__READY_PATH__', "/$Token/rendered")
            } elseif ($request -like "POST /$Token/rendered HTTP/*") {
                $status = '204 No Content'
                $body = ''
                $rendered++
            } else {
                $status = '404 Not Found'
                $body = ''
            }
            $payload = [Text.Encoding]::UTF8.GetBytes($body)
            $header = [Text.Encoding]::ASCII.GetBytes(
                "HTTP/1.1 $status`r`nContent-Type: text/html; charset=utf-8`r`n" +
                "Content-Length: $($payload.Length)`r`nCache-Control: no-store`r`nConnection: close`r`n`r`n")
            $stream.Write($header, 0, $header.Length)
            $stream.Write($payload, 0, $payload.Length)
        } catch [IO.IOException] {
            # A speculative or cancelled connection can close before sending a request.
        } finally {
            $client.Dispose()
        }
    }
    return $rendered
}

function Read-TabSnapshot([string]$Profile) {
    $snapshotBytes = $null
    try {
        $encrypted = [IO.File]::ReadAllBytes((Join-Path $Profile 'tabs.dat'))
        $snapshotBytes = [Security.Cryptography.ProtectedData]::Unprotect(
            $encrypted, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
        [Text.Encoding]::UTF8.GetString($snapshotBytes) | ConvertFrom-Json
    } catch {
        throw 'Could not read the encrypted test tab snapshot.'
    } finally {
        if ($snapshotBytes) { [Array]::Clear($snapshotBytes, 0, $snapshotBytes.Length) }
    }
}

function Invoke-TabScenario($Listener, $Token, $Profile) {
    $previous = $env:COEUR_BROWSER_TAB_SMOKE
    $env:COEUR_BROWSER_TAB_SMOKE = '1'
    try {
        foreach ($pass in 1,2) {
            $seen = @{}
            $watch = [Diagnostics.Stopwatch]::StartNew()
            $samples = @{}
            $readyPosts = 0
            $root = Start-Process -FilePath $exePath -WorkingDirectory (Split-Path $exePath) -PassThru
            try {
                [void]$root.StartTime
                while (!$root.HasExited) {
                    $readyPosts += Receive-FixtureRequest $Listener $Token
                    $processes = @(Get-BrowserProcesses $root $seen)
                    $root.Refresh()
                    $label = $root.MainWindowTitle
                    if ($label -match '^(Ten loaded [123]|One remaining [123]|Save two|Restore verified)$') {
                        $samples[$label] = [pscustomobject]@{
                            Processes = $processes.Count
                            PrivateMiB = [math]::Round(($processes | Measure-Object PrivateBytes -Sum).Sum / 1MB, 2)
                        }
                    }
                    if ($watch.Elapsed.TotalSeconds -gt 45) { throw "Tab pass $pass timeout ($label)" }
                    Start-Sleep -Milliseconds 80
                }
                if ($root.ExitCode -ne 0) { throw "Tab pass $pass exit $($root.ExitCode)" }
                $end = $watch.Elapsed.TotalSeconds + 10
                while (($remaining = @(Get-BrowserProcesses $root $seen)).Count) {
                    if ($watch.Elapsed.TotalSeconds -gt $end) {
                        throw "Tab pass $pass left child PIDs $($remaining.Id -join ', ')."
                    }
                    Start-Sleep -Milliseconds 100
                }
                $readyPosts += Receive-FixtureRequest $Listener $Token
                if ($readyPosts -lt 1) { throw "Tab pass $pass did not report JavaScript readiness." }
                $state = Read-TabSnapshot $Profile
                if ($state.tabs[0].id -ne 1 -or $state.tabs[0].url -ne $env:COEUR_BROWSER_URL -or
                    $state.tabs[0].title -ne 'Browser smoke fixture') { throw 'First tab changed' }
                if ($pass -eq 1) {
                    if ($state.tabs.Count -ne 2 -or $state.active -ne 20 -or $state.tabs[1].id -ne 20 -or
                        $state.tabs[1].url -ne "$env:COEUR_BROWSER_URL#restored" -or
                        $state.tabs[1].title -ne 'Browser smoke fixture' -or
                        $samples.Count -ne 7 -or !$samples['Save two']) {
                        $correctUrl = $state.tabs[1].url -eq "$env:COEUR_BROWSER_URL#restored"
                        $correctTitle = $state.tabs[1].title -eq 'Browser smoke fixture'
                        throw "Tab test failed. Samples $($samples.Keys -join ', '), count $($state.tabs.Count), active $($state.active), second ID $($state.tabs[1].id), URL match $correctUrl, title match $correctTitle"
                    }
                } elseif ($state.tabs.Count -ne 1 -or $state.active -ne 1 -or !$samples['Restore verified']) {
                    throw 'Lazy restore or last-tab close failed'
                }
                [pscustomobject]@{
                    Pass = $pass
                    Milestones = $samples
                    ReadyPosts = $readyPosts
                    ObservedPids = $seen.Count
                    Remaining = 0
                }
            } finally {
                Stop-BrowserProcesses $root $seen
            }
        }
    } finally { $env:COEUR_BROWSER_TAB_SMOKE = $previous }
}

function Invoke-BrowserCheck([int]$Run) {
    $token = [Guid]::NewGuid().ToString('N')
    $tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    $profile = Join-Path $tempRoot "coeur-browser-qa-$token"
    [void][IO.Directory]::CreateDirectory($profile)
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $rootProcess = $null
    $seen = @{}
    try {
        $listener.Start()
        $port = $listener.LocalEndpoint.Port
        $previousProfile = $env:COEUR_BROWSER_PROFILE
        $previousUrl = $env:COEUR_BROWSER_URL
        $env:COEUR_BROWSER_PROFILE = $profile
        $env:COEUR_BROWSER_URL = "http://127.0.0.1:$port/$token"
        $clock = [Diagnostics.Stopwatch]::StartNew()
        try {
            if ($Mode -eq 'Tabs') { return Invoke-TabScenario $listener $token $profile }
            $rootProcess = Start-Process -FilePath $exePath -WorkingDirectory (Split-Path $exePath) -PassThru
            # Cache StartTime while the process handle is live.
            [void]$rootProcess.StartTime
        } finally {
            $env:COEUR_BROWSER_PROFILE = $previousProfile
            $env:COEUR_BROWSER_URL = $previousUrl
        }

        while (-not (Receive-FixtureRequest $listener $token)) {
            if ($rootProcess.HasExited) { throw "Browser exited during startup with code $($rootProcess.ExitCode)." }
            [void]@(Get-BrowserProcesses $rootProcess $seen)
            if ($clock.Elapsed.TotalSeconds -ge 30) { throw 'Fixture did not signal rendering within 30 seconds.' }
            Start-Sleep -Milliseconds 100
        }
        $readyMs = [math]::Round($clock.Elapsed.TotalMilliseconds)

        $steady = $null
        if ($Mode -eq 'Benchmark') {
            $settleUntil = $clock.Elapsed.TotalSeconds + $SettleSeconds
            while ($clock.Elapsed.TotalSeconds -lt $settleUntil) {
                [void](Receive-FixtureRequest $listener $token)
                [void]@(Get-BrowserProcesses $rootProcess $seen)
                Start-Sleep -Milliseconds 250
            }
            $startedAt = $clock.Elapsed.TotalSeconds
            $firstCpu = @{}
            $lastCpu = @{}
            $samples = [Collections.Generic.List[double]]::new()
            $maxProcesses = 0
            do {
                [void](Receive-FixtureRequest $listener $token)
                $processes = @(Get-BrowserProcesses $rootProcess $seen)
                if ($rootProcess.HasExited) { throw 'Browser exited during measurement.' }
                foreach ($entry in $processes) {
                    if ($samples.Count -eq 0) { $firstCpu[$entry.Key] = $entry.CpuSeconds }
                    $lastCpu[$entry.Key] = $entry.CpuSeconds
                }
                $samples.Add(($processes | Measure-Object -Property PrivateBytes -Sum).Sum / 1MB)
                $maxProcesses = [math]::Max($maxProcesses, $processes.Count)
                $elapsed = $clock.Elapsed.TotalSeconds - $startedAt
                if ($elapsed -lt $MeasureSeconds) { Start-Sleep -Milliseconds 250 }
            } while ($elapsed -lt $MeasureSeconds)
            $cpuSeconds = 0.0
            foreach ($key in $lastCpu.Keys) { $cpuSeconds += $lastCpu[$key] - $firstCpu[$key] }
            $steady = [pscustomobject]@{
                Samples = $samples.Count
                DurationSeconds = [math]::Round($elapsed, 2)
                PeakProcesses = $maxProcesses
                MedianPrivateMiB = [math]::Round((Get-Median $samples), 2)
                PeakPrivateMiB = [math]::Round(($samples | Measure-Object -Maximum).Maximum, 2)
                MeanCpuPercentOfOneLogicalCore = [math]::Round(100 * $cpuSeconds / $elapsed, 2)
            }
        }

        [void]@(Get-BrowserProcesses $rootProcess $seen)
        $windowClock = [Diagnostics.Stopwatch]::StartNew()
        while (-not $rootProcess.HasExited -and $windowClock.Elapsed.TotalSeconds -lt 5) {
            $rootProcess.Refresh()
            if ($rootProcess.MainWindowHandle -ne [IntPtr]::Zero) { break }
            Start-Sleep -Milliseconds 100
        }
        if ($rootProcess.HasExited -or -not $rootProcess.CloseMainWindow()) {
            throw 'The benchmark could not request closure of the browser window.'
        }
        $closeClock = [Diagnostics.Stopwatch]::StartNew()
        do {
            $remaining = @(Get-BrowserProcesses $rootProcess $seen)
            if ($remaining.Count -eq 0 -and $rootProcess.HasExited) { break }
            if ($closeClock.Elapsed.TotalSeconds -ge 15) {
                throw "Browser process tree did not exit within 15 seconds. Remaining PIDs $($remaining.Id -join ', ')."
            }
            Start-Sleep -Milliseconds 100
        } while ($true)
        if ($rootProcess.ExitCode -ne 0) { throw "Browser exit code was $($rootProcess.ExitCode)." }
        [pscustomobject]@{
            Run = $Run
            FixtureReadyMs = $readyMs
            CloseTreeMs = [math]::Round($closeClock.Elapsed.TotalMilliseconds)
            ObservedPids = $seen.Count
            Steady = $steady
        }
    } finally {
        $listener.Stop()
        if ($rootProcess) {
            Stop-BrowserProcesses $rootProcess $seen
        }
        $resolvedProfile = [IO.Path]::GetFullPath($profile)
        if ((Split-Path -Parent $resolvedProfile).TrimEnd('\') -eq $tempRoot.TrimEnd('\') -and
            (Split-Path -Leaf $resolvedProfile) -eq "coeur-browser-qa-$token") {
            Remove-Item -LiteralPath $resolvedProfile -Recurse -Force -ErrorAction Continue
        }
    }
}

function Get-Median($Values) {
    $sorted = @($Values | Sort-Object)
    $mid = [int][math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2 -eq 1) { return $sorted[$mid] }
    return ($sorted[$mid - 1] + $sorted[$mid]) / 2
}

if ($Mode -eq 'Tabs' -or ($Mode -eq 'Smoke' -and !$PSBoundParameters.ContainsKey('Runs'))) { $Runs = 1 }
$checks = @(for ($run = 1; $run -le $Runs; $run++) { Invoke-BrowserCheck $run })
$summary = $null
if ($Mode -eq 'Benchmark') {
    $memory = @($checks | ForEach-Object { $_.Steady.MedianPrivateMiB })
    $cpu = @($checks | ForEach-Object { $_.Steady.MeanCpuPercentOfOneLogicalCore })
    $summary = [pscustomobject]@{
        MedianPrivateMiB = Get-Median $memory
        MinPrivateMiB = ($memory | Measure-Object -Minimum).Minimum
        MaxPrivateMiB = ($memory | Measure-Object -Maximum).Maximum
        PeakPrivateMiB = ($checks.Steady.PeakPrivateMiB | Measure-Object -Maximum).Maximum
        MedianCpuPercentOfOneLogicalCore = Get-Median $cpu
        MinCpuPercentOfOneLogicalCore = ($cpu | Measure-Object -Minimum).Minimum
        MaxCpuPercentOfOneLogicalCore = ($cpu | Measure-Object -Maximum).Maximum
    }
}
[pscustomobject]@{
    Mode = $Mode
    ExeSha256 = (Get-FileHash -LiteralPath $exePath).Hash
    BrowserDllSha256 = (Get-FileHash (Join-Path (Split-Path $exePath) 'coeur_browser.dll')).Hash
    WindowsVersion = [Environment]::OSVersion.Version.ToString()
    PowerShellVersion = $PSVersionTable.PSVersion.ToString()
    CPU = $env:PROCESSOR_IDENTIFIER
    LogicalProcessors = [Environment]::ProcessorCount
    SettleSeconds = if ($Mode -eq "Benchmark") { $SettleSeconds }
    MeasureSeconds = if ($Mode -eq "Benchmark") { $MeasureSeconds }
    Runs = $checks
    Summary = $summary
} | ConvertTo-Json -Depth 5
