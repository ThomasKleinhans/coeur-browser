#requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateSet('Smoke', 'Benchmark')][string]$Mode = 'Smoke',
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

function Receive-FixtureRequest($Listener, [string]$Token) {
    $rendered = $false
    for ($i = 0; $i -lt 4 -and $Listener.Pending(); $i++) {
        $client = $Listener.AcceptTcpClient()
        try {
            $client.ReceiveTimeout = 500
            $client.SendTimeout = 500
            $stream = $client.GetStream()
            $buffer = [byte[]]::new(16384)
            $count = 0
            $timer = [Diagnostics.Stopwatch]::StartNew()
            $headers = ''
            while ($count -lt $buffer.Length -and $timer.ElapsedMilliseconds -lt 500) {
                $n = $stream.Read($buffer, $count, $buffer.Length - $count)
                if (!$n) { break }
                $count += $n
                $headers = [Text.Encoding]::ASCII.GetString($buffer, 0, $count)
                if ($headers.Contains("`r`n`r`n")) { break }
            }
            if (!$headers.Contains("`r`n`r`n")) { continue }
            $request = $headers.Split("`r")[0]
            if ($request -like "GET /$Token HTTP/*") {
                $status = '200 OK'
                $body = $fixture.Replace('__READY_PATH__', "/$Token/rendered")
            } elseif ($request -like "POST /$Token/rendered HTTP/*") {
                $status = '204 No Content'
                $body = ''
                $rendered = $true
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

function Invoke-BrowserCheck([int]$Run) {
    $token = [Guid]::NewGuid().ToString('N')
    $tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    $profile = Join-Path $tempRoot "rust-browser-qa-$token"
    [void][IO.Directory]::CreateDirectory($profile)
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $rootProcess = $null
    $seen = @{}
    try {
        $listener.Start()
        $port = $listener.LocalEndpoint.Port
        $previousProfile = $env:RUST_BROWSER_PROFILE
        $previousUrl = $env:RUST_BROWSER_URL
        $env:RUST_BROWSER_PROFILE = $profile
        $env:RUST_BROWSER_URL = "http://127.0.0.1:$port/$token"
        $clock = [Diagnostics.Stopwatch]::StartNew()
        try {
            $rootProcess = Start-Process -FilePath $exePath -WorkingDirectory (Split-Path $exePath) -PassThru
            # Cache StartTime while the process handle is live.
            [void]$rootProcess.StartTime
        } finally {
            $env:RUST_BROWSER_PROFILE = $previousProfile
            $env:RUST_BROWSER_URL = $previousUrl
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
            # Restrict fallback cleanup to verified instances of this run's processes.
            try {
                foreach ($entry in @(Get-BrowserProcesses $rootProcess $seen)) {
                    $process = Get-Process -Id $entry.Id -ErrorAction SilentlyContinue
                    if (-not $process) { continue }
                    try {
                        if ($process.StartTime.Ticks -eq $seen[$entry.Id]) {
                            $process.Kill()
                            [void]$process.WaitForExit(3000)
                        }
                    } catch {
                        if (-not $process.HasExited) { Write-Warning "Cleanup failed for PID $($entry.Id)." }
                    } finally {
                        $process.Dispose()
                    }
                }
            } catch {
                Write-Warning "Could not enumerate the process tree for cleanup. $_"
            } finally {
                $rootProcess.Dispose()
            }
        }
        $resolvedProfile = [IO.Path]::GetFullPath($profile)
        if ((Split-Path -Parent $resolvedProfile).TrimEnd('\') -eq $tempRoot.TrimEnd('\') -and
            (Split-Path -Leaf $resolvedProfile) -eq "rust-browser-qa-$token") {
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

if ($Mode -eq 'Smoke') { $Runs = 1 }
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
    BrowserDllSha256 = (Get-FileHash (Join-Path (Split-Path $exePath) 'rust_browser.dll')).Hash
    WindowsVersion = [Environment]::OSVersion.Version.ToString()
    PowerShellVersion = $PSVersionTable.PSVersion.ToString()
    CPU = $env:PROCESSOR_IDENTIFIER
    LogicalProcessors = [Environment]::ProcessorCount
    SettleSeconds = $SettleSeconds
    MeasureSeconds = $MeasureSeconds
    Runs = $checks
    Summary = $summary
} | ConvertTo-Json -Depth 5
