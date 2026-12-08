# sample-counters.ps1 - crossing rates (R05, R06), counter level, no administrator rights.
#
# Reads the System, Process, Thread ("Tråd") and GPU Engine performance-counter
# categories about once a second as raw cumulative values and appends them to
# a CSV file under %TEMP%\crossing-rates\. Optionally starts one workload
# process and marks when it started and ended. It starts nothing else and
# leaves behind exactly one CSV file plus, when a workload runs, its stdout
# and stderr files next to it. It changes no setting.
#
# The raw file names every process on the machine by image name (not by
# path) and holds no user name. It is private working data: keep it under
# %TEMP%, never copy it into the repository, and delete it once
# crossings.exe has written the aggregates.
#
# Usage:
#   pwsh -File sample-counters.ps1 -Tag idle -Seconds 120
#   pwsh -File sample-counters.ps1 -Tag pilot -PreSeconds 5 -PostSeconds 5 `
#        -WorkloadExe rustc -WorkloadArgs '-O --test x.rs -o x.exe' -WorkDir C:\...
#   pwsh -File sample-counters.ps1 -Tag build-1 -PreSeconds 2 -WaitForTag build-1 `
#        -WaitTimeoutSeconds 300 -WorkloadExe cargo -WorkloadArgs 'build --release --offline' -WorkDir C:\...
#   (starts the workload 2 s after an elevated "trace-admin.ps1 -Tag build-1"
#   has confirmed both its sessions; see -WaitForTag below)
#
# CSV rows (t = seconds since the sampler started, from a monotonic clock):
#   M,t,<what>,<value>              meta: sampler pid, workload pid and start, marks
#   S,t,syscalls,cswitches,filetime System, raw cumulative counts; wall clock (UTC FILETIME)
#   P,t,pid,ppid,name,cpu100ns,pagefaults,ioread,iowrite,ioother,created
#                                   created: the process's creation time (UTC
#                                   FILETIME), the "elapsed time" counter's raw
#                                   value; with the pid it identifies a process
#   T,t,pid,tid,cswitches,created   every thread, raw cumulative; created: the
#                                   thread's creation time (UTC FILETIME, its
#                                   "elapsed time" raw value), since 2026-12-08
#   G,t,pid,engtype,running100ns,engine
#                                   GPU engine running time per engine; engine:
#                                   its identity (luid_..._phys_N_eng_N), since
#                                   2026-12-08
# Meta lines counter_type_syscalls, counter_type_cswitches and
# counter_type_thread_cswitches give each counter's .NET type (on this
# machine RateOfCountsPerSecond32: a 32-bit raw value that wraps), since
# 2026-12-08.
#   F,t,availableMB                 available physical memory (whole machine)
# Each read is one snapshot of all four categories.

[CmdletBinding()]
param(
    [Parameter(Mandatory)] [ValidatePattern('^[a-z0-9-]{1,40}$')] [string] $Tag,
    [ValidateRange(0, 3600)] [int] $Seconds = 0,
    [ValidateRange(0, 600)] [int] $PreSeconds = 5,
    [ValidateRange(0, 600)] [int] $PostSeconds = 5,
    [ValidateRange(250, 10000)] [int] $IntervalMs = 1000,
    [ValidateRange(1, 7200)] [int] $MaxWorkloadSeconds = 1800,
    [string] $WorkloadExe,
    [string] $WorkloadArgs = '',
    [string] $WorkDir = (Get-Location).Path,
    [ValidatePattern('^[a-z0-9-]{1,40}$')] [string] $WaitForTag,
    [ValidateRange(1, 1800)] [int] $WaitTimeoutSeconds = 300
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not $WorkloadExe -and $Seconds -le 0) { throw 'Give -Seconds for a run without a workload, or -WorkloadExe.' }
if ($WorkloadExe -and $Seconds -gt 0) { throw 'Give either -Seconds or -WorkloadExe, not both.' }
if ($WaitForTag -and -not $WorkloadExe) { throw '-WaitForTag needs -WorkloadExe.' }

# -WaitForTag TAG: sample as usual, but start the workload only once
# "trace-admin.ps1 -Tag TAG" is ready, then -PreSeconds later. Ready means all
# of: %TEMP%\crossing-rates\TAG.ready exists, was last written after this
# sampler started, names exactly this tag's two part files
# (%TEMP%\crossing-rates\TAG.kernel.etl and TAG.gpu.etl), and both are
# regular files held open by their writer (an exclusive open is refused
# with a sharing violation; third review of 2026-12-08, finding 7). The admin script writes the file
# only after it has confirmed both sessions writing those files, and deletes
# it before it stops them. Without administrator rights this is the only
# sign of a live kernel session (trace-admin.ps1, A1); it needs no logman.
# The file must be ABSENT at the start: one left by an interrupted run
# refuses. The state is checked at every sample of the wait and the pre-roll
# and once more right before the launch; a trace that stops being ready in
# the pre-roll refuses. The deadline is checked after each check, so a trace
# that becomes ready only after -WaitTimeoutSeconds starts nothing. Every
# refusal starts no workload and leaves the CSV of the samples so far. A
# trace that ends while the workload still runs is recorded in the CSV
# (meta "ready_gone"), not refused. The sampler sees that only at its next
# sample: if by then the workload has exited too, which ended first is not
# known, and it records "ready_gone_order_unknown" instead (finding 8).
# Held: $path is an existing regular file and an exclusive open of it is
# refused with a sharing violation (0x80070020). Any other failure (not a
# file, gone since the check, access denied) is not evidence of a writer.
function Test-Held([string] $path) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return $false }
    try { $fs = [IO.File]::Open($path, 'Open', 'Read', 'None'); $fs.Dispose(); return $false }
    catch {
        $e = $_.Exception
        while ($e -is [Management.Automation.MethodInvocationException] -and $e.InnerException) { $e = $e.InnerException }
        return ($e -is [IO.IOException] -and ($e.HResult -band 0xFFFF) -eq 32)
    }
}
# Whether a field of the ready file names exactly $want (full paths, whole,
# case ignored).
function Test-IsPath([string] $got, [string] $want) {
    if (-not $got -or -not [IO.Path]::IsPathFullyQualified($got)) { return $false }
    try { return [string]::Equals([IO.Path]::GetFullPath($got), [IO.Path]::GetFullPath($want), [StringComparison]::OrdinalIgnoreCase) } catch { return $false }
}
function Get-ReadyState([string] $tag) {
    $f = Join-Path $dir "$tag.ready"
    if (-not (Test-Path -LiteralPath $f)) { return 'absent' }
    if ((Get-Item -LiteralPath $f).LastWriteTimeUtc -lt $startUtc) { return 'stale' }
    $kv = @{}
    foreach ($l in @(Get-Content -LiteralPath $f)) { if ($l -match '^(\w+)=(.*)$') { $kv[$Matches[1]] = $Matches[2] } }
    if ($kv['tag'] -ne $tag -or -not $kv['kernel'] -or -not $kv['gpu']) { return 'malformed' }
    $k = Join-Path $dir "$tag.kernel.etl"; $g = Join-Path $dir "$tag.gpu.etl"
    if (-not (Test-IsPath $kv['kernel'] $k) -or -not (Test-IsPath $kv['gpu'] $g)) { return 'wrong-files' }
    if (-not (Test-Held $k) -or -not (Test-Held $g)) { return 'not-held' }
    return 'ready'
}

$dir = Join-Path $env:TEMP 'crossing-rates'
New-Item -ItemType Directory -Force -Path $dir | Out-Null

# A trace of trace-admin.ps1 still running (or still merging) holds its part
# files <Tag>.kernel.etl / <Tag>.gpu.etl open. Without administrator rights
# this is the only sign of a running kernel session (A1 of trace-admin.ps1),
# so any part file that cannot be opened exclusively refuses the run before
# anything is written. A part file that opens is a leftover of a failed
# merge: reported, not refused.
foreach ($pf in @(Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.Name -match '\.(kernel|gpu)\.etl$' })) {
    try {
        $fs = [IO.File]::Open($pf.FullName, 'Open', 'Read', 'None'); $fs.Dispose()
        "note: leftover part file $($pf.Name) is not held open (a failed merge?); delete it by hand"
    } catch {
        throw "The trace part file $($pf.Name) is held open: a trace session or its merge is still running. Nothing was started."
    }
}
$startUtc = [DateTime]::UtcNow
if ($WaitForTag -and (Test-Path -LiteralPath (Join-Path $dir "$WaitForTag.ready"))) {
    throw "$WaitForTag.ready already exists in $dir before the trace was started: a leftover of an interrupted run? Nothing was started."
}
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$out = Join-Path $dir "$Tag-$stamp.csv"
if (Test-Path $out) { throw "Refusing to overwrite $out" }

# Category names are localized on this machine (sv-SE): Thread is "Tråd".
# The counter keys come back in English for System and Process and in
# Swedish for Tråd; each lookup accepts both.
function Get-Cat([string[]] $names) {
    foreach ($n in $names) { if ([System.Diagnostics.PerformanceCounterCategory]::Exists($n)) { return [System.Diagnostics.PerformanceCounterCategory]::new($n) } }
    throw "None of the counter categories exists: $($names -join ', ')"
}
function Get-Key($data, [string[]] $names) {
    foreach ($n in $names) { if ($data.Contains($n)) { return $data[$n] } }
    throw "None of the counters exists: $($names -join ', ')"
}
$catS = Get-Cat 'System'
$catP = Get-Cat 'Process'
$catT = Get-Cat 'Tråd', 'Thread'
$catG = Get-Cat 'GPU Engine'
$catM = Get-Cat 'Minne', 'Memory'

$sw = [Diagnostics.Stopwatch]::StartNew()
$w = [IO.StreamWriter]::new($out, $false, [Text.UTF8Encoding]::new($false))
$inv = [Globalization.CultureInfo]::InvariantCulture
function T { $sw.Elapsed.TotalSeconds.ToString('F3', $inv) }
function Write-Meta([string] $what, $value) { $w.WriteLine("M,$(T),$what,$value") }

function Read-Snapshot {
    $t = T
    $ft = [DateTime]::UtcNow.ToFileTimeUtc()
    $s = $catS.ReadCategory()
    $sc = @((Get-Key $s 'system calls/sec', 'systemanrop per sekund').Values)[0].RawValue
    $cs = @((Get-Key $s 'context switches/sec', 'kontextbyten/s').Values)[0].RawValue
    $w.WriteLine("S,$t,$sc,$cs,$ft")

    $p = $catP.ReadCategory()
    $pid_ = Get-Key $p 'id process', 'process-id'
    $ppid = Get-Key $p 'creating process id', 'skaparens process-id'
    $cpu = Get-Key $p '% processor time', '% processortid'
    $pf = Get-Key $p 'page faults/sec', 'sidfel per sekund'
    $ior = Get-Key $p 'io read operations/sec', 'i/o-läsningsåtgärder per sekund'
    $iow = Get-Key $p 'io write operations/sec', 'i/o-skrivningsåtgärder per sekund'
    $ioo = Get-Key $p 'io other operations/sec', 'andra i/o-åtgärder per sekund'
    $born = Get-Key $p 'elapsed time', 'förfluten tid'
    foreach ($inst in $pid_.Keys) {
        if ($inst -eq '_Total' -or $inst -eq '_total') { continue }
        $name = ($inst -replace '#\d+$', '') -replace ',', '_'
        $w.WriteLine("P,$t,$($pid_[$inst].RawValue),$($ppid[$inst].RawValue),$name,$($cpu[$inst].RawValue),$($pf[$inst].RawValue),$($ior[$inst].RawValue),$($iow[$inst].RawValue),$($ioo[$inst].RawValue),$($born[$inst].RawValue)")
    }

    $th = $catT.ReadCategory()
    $tp = Get-Key $th 'process-id', 'id process'
    $tt = Get-Key $th 'tråd-id', 'id thread'
    $tc = Get-Key $th 'kontextbyten/s', 'context switches/sec'
    $tb = Get-Key $th 'förfluten tid', 'elapsed time'
    foreach ($inst in $tc.Keys) {
        if ($inst -like '_Total*') { continue }
        $w.WriteLine("T,$t,$($tp[$inst].RawValue),$($tt[$inst].RawValue),$($tc[$inst].RawValue),$($tb[$inst].RawValue)")
    }

    $m = $catM.ReadCategory()
    $w.WriteLine("F,$t,$(@((Get-Key $m 'tillgängliga megabyte', 'available mbytes').Values)[0].RawValue)")

    $g = $catG.ReadCategory()
    $gr = Get-Key $g 'running time'
    foreach ($inst in $gr.Keys) {
        if ($inst -match '^pid_(\d+)_(.*)_engtype_(.+)$') { $w.WriteLine("G,$t,$($Matches[1]),$($Matches[3] -replace ',', '_'),$($gr[$inst].RawValue),$($Matches[2] -replace ',', '_')") }
    }
}

$proc = $null
try {
    Write-Meta 'sampler_pid' $PID
    Write-Meta 'interval_ms' $IntervalMs
    Write-Meta 'logical_processors' ([Environment]::ProcessorCount)
    $s0 = $catS.ReadCategory(); $t0 = $catT.ReadCategory()
    Write-Meta 'counter_type_syscalls' (@((Get-Key $s0 'system calls/sec', 'systemanrop per sekund').Values)[0].Sample.CounterType)
    Write-Meta 'counter_type_cswitches' (@((Get-Key $s0 'context switches/sec', 'kontextbyten/s').Values)[0].Sample.CounterType)
    Write-Meta 'counter_type_thread_cswitches' (@((Get-Key $t0 'kontextbyten/s', 'context switches/sec').Values)[0].Sample.CounterType)
    $deadline = $null
    $phase = if ($WaitForTag) { 'wait' } elseif ($WorkloadExe) { 'pre' } else { 'run' }
    $phaseEnd = if ($WorkloadExe) { $PreSeconds } else { $Seconds }
    $phaseStart = 0.0
    if (-not $WorkloadExe) { Write-Meta 'window_start' (T) }
    $readyGone = $false
    if ($WaitForTag) {
        Write-Meta 'wait_for_tag' $WaitForTag
        "waiting up to $WaitTimeoutSeconds s for trace '$WaitForTag' to be ready; the workload starts $PreSeconds s after that"
    }
    while ($true) {
        $next = $sw.Elapsed.TotalMilliseconds + $IntervalMs
        Read-Snapshot
        $now = $sw.Elapsed.TotalSeconds
        if ($phase -eq 'wait') {
            $state = Get-ReadyState $WaitForTag
            if ($sw.Elapsed.TotalSeconds -ge $WaitTimeoutSeconds) {
                Write-Meta 'wait_timeout' (T)
                throw "Trace '$WaitForTag' was not ready within $WaitTimeoutSeconds s (last state: $state). The workload was NOT started."
            }
            if ($state -eq 'ready') {
                Write-Meta 'ready_seen' (T)
                "trace '$WaitForTag' ready at {0:HH:mm:ss.fff}" -f (Get-Date)
                $phase = 'pre'; $phaseStart = $sw.Elapsed.TotalSeconds
            }
        } elseif ($phase -eq 'pre' -and $WaitForTag -and ($state = Get-ReadyState $WaitForTag) -ne 'ready') {
            Write-Meta 'ready_lost' (T)
            throw "Trace '$WaitForTag' stopped being ready during the pre-roll (state: $state). The workload was NOT started."
        } elseif ($phase -eq 'pre' -and $now - $phaseStart -ge $phaseEnd) {
            if ($WaitForTag -and ($state = Get-ReadyState $WaitForTag) -ne 'ready') {
                Write-Meta 'ready_lost' (T)
                throw "Trace '$WaitForTag' was not ready at launch (state: $state). The workload was NOT started."
            }
            $so = Join-Path $dir "$Tag-$stamp.stdout.txt"; $se = Join-Path $dir "$Tag-$stamp.stderr.txt"
            $sp = @{ FilePath = $WorkloadExe; WorkingDirectory = $WorkDir; NoNewWindow = $true; PassThru = $true; RedirectStandardOutput = $so; RedirectStandardError = $se }
            if ($WorkloadArgs) { $sp.ArgumentList = $WorkloadArgs }
            $proc = Start-Process @sp
            Write-Meta 'workload_pid' $proc.Id
            try { Write-Meta 'workload_created' $proc.StartTime.ToFileTimeUtc() } catch { Write-Meta 'workload_created_unavailable' 1 }
            Write-Meta 'window_start' (T)
            "workload started at {0:HH:mm:ss.fff}, pid $($proc.Id)" -f (Get-Date)
            $phase = 'work'; $phaseStart = $now
        } elseif ($phase -eq 'work') {
            if ($WaitForTag -and -not $readyGone -and (Get-ReadyState $WaitForTag) -ne 'ready') {
                # Checked after the trace was seen gone: a workload still
                # running now was running when the trace ended.
                $readyGone = $true
                if ($proc.HasExited) {
                    Write-Meta 'ready_gone_order_unknown' (T)
                    "note: trace '$WaitForTag' and the workload both ended before {0:HH:mm:ss.fff}; which ended first is not known" -f (Get-Date)
                } else {
                    Write-Meta 'ready_gone' (T)
                    "note: trace '$WaitForTag' stopped being ready at {0:HH:mm:ss.fff}, while the workload runs" -f (Get-Date)
                }
            }
            if ($proc.HasExited) {
                Write-Meta 'window_end' (T)
                Write-Meta 'workload_exit' $proc.ExitCode
                try { Write-Meta 'workload_exited' $proc.ExitTime.ToUniversalTime().ToFileTimeUtc() } catch { Write-Meta 'workload_exited_unavailable' 1 }
                $phase = 'post'; $phaseStart = $sw.Elapsed.TotalSeconds; $phaseEnd = $PostSeconds
            } elseif ($now - $phaseStart -ge $MaxWorkloadSeconds) {
                throw "Workload still running after $MaxWorkloadSeconds s; stopping the sampler (the workload is left to finish)."
            }
        } elseif ($phase -eq 'run' -and $now - $phaseStart -ge $phaseEnd) {
            Write-Meta 'window_end' (T); break
        } elseif ($phase -eq 'post' -and $now - $phaseStart -ge $phaseEnd) { break }
        $wait = $next - $sw.Elapsed.TotalMilliseconds
        if ($wait -gt 0) { Start-Sleep -Milliseconds ([int]$wait) }
    }
    $me = Get-Process -Id $PID
    Write-Meta 'sampler_cpu_s' $me.TotalProcessorTime.TotalSeconds.ToString('F3', $inv)
    Write-Meta 'done' (T)
} finally {
    $w.Dispose()
}
Write-Output $out
