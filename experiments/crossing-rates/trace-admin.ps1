# trace-admin.ps1 - crossing rates (R05, R06), kernel tracing. ADMINISTRATOR SHELL.
#
# WHAT IT STARTS: two ETW trace sessions through the Windows Performance
# Toolkit's xperf.exe, for a requested -Seconds seconds:
#   1. "NT Kernel Logger" (the kernel session): process and thread start and
#      end, image loads, context switches, disk I/O, file I/O, virtual
#      allocation, and with -Syscalls also every system call entry and exit.
#      -CpuSamples adds PROFILE+DISPATCHER and -stackwalk Profile for
#      experiments/kernel-time-split. Stack walking adds CPU per sample.
#      A -CpuSamples run's figures do not replace crossing-rate figures.
#      (Not named -Profile: $PROFILE is an automatic variable.)
#   2. "crossings-gpu": the provider Microsoft-Windows-DxgKrnl with the
#      keywords Base, Profiler, GPUScheduler, HardwareSchedulingLog and
#      Present (0x0C008003), level 5.
# It starts no other process than xperf.exe and logman.exe, and changes no
# setting. Each session is marked "attempted" before its start runs. After
# the start it is "confirmed" only if the start returned 0 and logman's
# Output Location field for that session is, as a whole normalized path,
# this run's part file. In a finally block, which also runs after an error
# or Ctrl+C, every attempted session is resolved on its own: if logman does
# not list it, nothing is stopped; if logman shows it writing this run's part
# file at that moment (checked again right before the stop), it is stopped
# and must then be gone; in every other case (another file, logman failing,
# an answer without a single Output Location) it is NOT stopped and is
# reported unresolved.
#
# THE TRADE-OFF: this script never stops a session it cannot show to be its
# own, even at the price of leaving its own session running (for example if
# logman keeps failing, or if the elevated logman prints the path in another
# form, A8). Such a leftover is the user's to resolve, as below; until then
# ETW's -MaxFile stops it writing at the file-size cap, which is the
# backstop. A remaining race: between the check that shows a session writing
# this run's file and "xperf -stop", which stops by name, a few milliseconds
# pass; if this run's session ended and another program started a session of
# the same name in that gap, that one is stopped. xperf offers no stop by
# session identity.
#
# READINESS: once both sessions are confirmed it writes
# %TEMP%\crossing-rates\<Tag>.ready (the tag, both part files and the time),
# which sample-counters.ps1 -WaitForTag waits for before it starts a workload.
# Stopping begins by deleting that file, before any stop is attempted.
#
# WHAT IT LEAVES BEHIND: normally one file, %TEMP%\crossing-rates\<Tag>.etl,
# the two sessions merged; its two part files are deleted after the merge.
# The merge runs only if both sessions were confirmed and every attempted
# session ended resolved: stopped with exit code 0 and no longer listed;
# and if, right before it, the drive still has -MinFreeGB plus the parts'
# size free. Otherwise (a start that failed or was not confirmed, a confirmed
# session that ended before the stop, a stop that threw or returned
# non-zero, a session still running, an unresolved session, too little
# space) nothing is merged or deleted: the part files <Tag>.kernel.etl and <Tag>.gpu.etl
# stay, the script names them and each unresolved session with what logman
# showed, and it exits with code 4. The success line "every attempted
# session is accounted for" prints only when every attempted session is
# stopped and gone, or was never running.
#
# IF THE SCRIPT IS INTERRUPTED: ETW sessions outlive the process that started
# them. If this window is closed, pwsh is killed or the machine sleeps during
# the run, the finally block does not run and the sessions keep tracing until
# ETW's own -MaxFile limit ends them (A4, seen for the kernel session in
# test-6); nothing enforces the requested time then. The same holds for a session the finally block left
# unresolved. Stop them by hand in an elevated shell, but only a session
# that writes this run's part file. First check with
#   logman query "NT Kernel Logger" -ets
#   logman query crossings-gpu -ets
# whether its "Output Location" is exactly %TEMP%\crossing-rates\<Tag>.kernel.etl
# or <Tag>.gpu.etl (not a longer name that starts the same). Right after that
# check, and only then, stop it with
#   & 'C:\Program Files (x86)\Windows Kits\10\Windows Performance Toolkit\xperf.exe' -stop
#   & 'C:\Program Files (x86)\Windows Kits\10\Windows Performance Toolkit\xperf.exe' -stop crossings-gpu
# (the first stops whatever kernel logger runs, so never use it on a kernel
# logger that writes elsewhere), then delete the part files. The script
# prints the same instructions once both sessions have started. Check 5 of a
# later run names, for a session it finds running, the output location logman
# reports, says whether that is, whole, one of this script's part files, and
# gives a stop command only in that case. It stops nothing itself.
#
# PRIVATE DATA: the trace holds file paths and process names from the whole
# machine. It stays under %TEMP%, is never copied into the repository or
# published, and is deleted once the aggregates are checked.
#
# BOUNDS: -Seconds (10 to 600) is a target for normal operation, measured on
# a monotonic clock from the moment both sessions are confirmed and checked
# every 250 ms; it is not a hard limit if the script is killed. File size:
# -MaxFileMB per session (1024 to 8192; below 1024 refused at check 1), set
# as ETW's -MaxFile with sequential mode, and checked by this script every
# 250 ms, which stops both sessions once a part file reaches the cap minus
# max(5 %, 768 MB): the kernel session's 512 MB of buffers, which can hold
# data not yet in the file, plus 256 MB. In test-6 a 95 % bound at a 50 MB
# cap was passed between two once-a-second checks and ETW ended the kernel
# session at the cap (A4). The size bound is a safety net that leaves a
# partial sample; a build trace sizes the cap so the time bound comes first.
# A size stop that then merges has not been run yet.
# MEMORY: the requested buffers are up to 512 MB (kernel, 1024 KB x 512) plus
# 128 MB (GPU, 1024 KB x 128) of non-paged memory; ETW may adjust them. There
# is no gate on free memory; the check-passed line prints it.
#
# CHECKS, in this order; each refuses before anything starts:
#   0. The run lock %TEMP%\crossing-rates\trace-admin.lock: opened
#      exclusively before any other check and held until the merge is done;
#      Windows deletes it when the handle closes, also if pwsh is killed. A
#      second invocation, whatever its tag, refuses while one runs (third
#      review, finding 1). -CheckOnly takes it too.
#   1. Started as its own process with pwsh -File (Test-FileStart; an
#      interrupted run ends the process with exit 5). Parameters in range
#      (PowerShell validation), and a -MaxFileMB of at
#      least 1024 so the size bound above is at least 256 MB (before the
#      lock).
#   2. xperf.exe exists at -XperfPath and its version is 10.0.*.
#   3. None of the three output files and no <Tag>.ready file exists yet.
#   4. The drive of %TEMP% has at least -MinFreeGB GB plus four times
#      -MaxFileMB free (two full parts and a merged copy as large as both,
#      A9); a point-in-time check, made again before the merge against the
#      parts' actual size.
#   5. No ETW session named "NT Kernel Logger", "crossings-gpu" or
#      "WPR_initiated_*" is running (see above for what the refusal says).
#   6. The shell is elevated.
#   With -CheckOnly the script stops after the checks and starts nothing.
#
# ASSUMPTIONS the checks rely on (state of 2026-12-07; A1 corrected, A8
# added, A2 and A8 revised after the second review, A9 added after the
# third, 2026-12-08):
#   A1 "logman query -ets" lists running ETW sessions, one per line, the name
#      first. ELEVATED, as this script runs, it lists the kernel session as
#      "NT Kernel Logger" (seen 2026-12-08 during the build-sys-1 trace).
#      NOT elevated, it lists "crossings-gpu" but never the kernel session,
#      and 'logman query "NT Kernel Logger" -ets' is refused (seen 2026-12-08
#      during build-1). So a non-elevated "no session running" check is blind
#      to the kernel logger. A single logman call can fail with 0x80071068
#      (ERROR_WMI_GUID_NOT_FOUND) when a session ends during the listing (seen
#      twice on 2026-12-08, not elevated); after starting and stopping, the
#      script retries a failed query twice, a second apart, before it calls
#      the state uncertain.
#   A2 "xperf -on <flags>" without -start uses the NT Kernel Logger. If that
#      session already runs, starting fails instead of taking it over
#      (consistent with the ETW StartTrace API; untested with this xperf).
#      A start that returns non-zero is not confirmed; the session is still
#      resolved in the finally block like any attempted one (stopped only if
#      logman shows it writing this run's file).
#   A3 Windows Performance Recorder names its sessions "WPR_initiated_*" and
#      may hold the system logger, so any of them refuses the run (a
#      conservative heuristic).
#   A4 ETW stops writing a sequential file at -MaxFile. Seen in test-6
#      (2026-12-08, -MaxFileMB 50): the kernel part reached exactly the cap,
#      ETW ended the kernel session itself, and the part had 54 lost
#      buffers. The script then reports it as "ended early" and the run as
#      NOT MERGED, parts kept, exit 4. Not yet seen for the GPU session.
#   A5 Free space is read from the drive that holds %TEMP%.
#   A6 Elevation means the current token is in the Administrators role.
#   A7 The DxgKrnl GUID and keywords are those "logman query providers
#      Microsoft-Windows-DxgKrnl" listed on this machine on 2026-12-07.
#   A8 'logman query <session> -ets', elevated, prints one line
#      "Output Location:      <full path>" with the path xperf was given with
#      -f (seen 2026-12-08, not elevated, for the file session LwtNetLog;
#      and elevated for the kernel logger and crossings-gpu in the test-2
#      run, 2026-12-08 13:41). If it does not, no start is confirmed, nothing is stopped,
#      both sessions are reported unresolved, and the script exits with
#      code 4; they are then the user's to stop by hand as above.
#   A9 The merged file is about as large as its two parts together (not
#      measured: test-2's parts were deleted by the merge, and only the
#      merged 151 MB was recorded).
# -TestSessionList adds lines to logman's session list; it exists only to test
# check 5's refusal without a real kernel session and can only make the script
# refuse more, never less. -TestWaitSeconds waits that long at the start of
# the main part, before the lock and any check, after printing "test wait:
# N s"; it exists only so trace-admin.tests.ps1 can interrupt a real run
# with Ctrl+C, and can only delay a run, never start anything. The functions below are tested without
# administrator rights by trace-admin.tests.ps1, against a mocked xperf and
# logman.
#
# Usage (after the orchestration session has read this file):
#   pwsh -NoProfile -File trace-admin.ps1 -Tag test-2 -Seconds 30 -CheckOnly
#   pwsh -NoProfile -File trace-admin.ps1 -Tag test-2 -Seconds 30
# The first traced run after a change is short and without -Syscalls: it is
# the test of the start, the ownership check (A8), the stop and the merge,
# none of which can run without administrator rights. Send its printed lines
# before the next run. If it exits with code 4, stop there and report it
# before anything else. Every run's last stdout line is
# "trace-admin ended: exit N (outcome)"; a run without it never reached the
# script's main part or was killed. Exit codes: 0 merged, or checks passed
# with -CheckOnly; 1 an unexpected error (its message on stderr); 3 refused
# before anything started; 4 not merged (a failed or incomplete capture, an
# unresolved session, too little space, or a failed merge; parts kept);
# 5 interrupted, for example by Ctrl+C (sessions stopped where shown to be
# this run's, no merge, parts kept).

[CmdletBinding()]
param(
    [Parameter(Mandatory)] [ValidatePattern('^[a-z0-9-]{1,40}$')] [string] $Tag,
    [Parameter(Mandatory)] [ValidateRange(10, 600)] [int] $Seconds,
    [ValidateRange(50, 8192)] [int] $MaxFileMB = 2048,
    [ValidateRange(1, 500)] [int] $MinFreeGB = 20,
    [switch] $Syscalls,
    [switch] $CheckOnly,
    [string] $XperfPath = 'C:\Program Files (x86)\Windows Kits\10\Windows Performance Toolkit\xperf.exe',
    [string] $TestSessionList,
    [ValidateRange(0, 60)] [int] $TestWaitSeconds = 0,
    [switch] $CpuSamples
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# ---------------------------------------------------------------------------
# FUNCTIONS. trace-admin.tests.ps1 loads these from this file without running
# the rest of it.

# True if this process was started as "pwsh -File <this script>": an
# argument -File (or an abbreviation of it: -f, -fi, -fil; also with -- or
# /) followed by a path that resolves, from $Cwd, to $ScriptPath. MAIN ends
# an interrupted run with [Environment]::Exit(5), which ends the whole
# process: run inside an interactive shell (& .\trace-admin.ps1, or dot-
# sourced), a Ctrl+C would close that shell, so such a start is refused.
function Test-FileStart([string[]] $CommandLineArgs, [string] $ScriptPath, [string] $Cwd) {
    for ($i = 1; $i -lt $CommandLineArgs.Count - 1; $i++) {
        if ($CommandLineArgs[$i] -match '^(--?|/)f(i(le?)?)?$') {
            $p = $CommandLineArgs[$i + 1]
            $full = $(if ([IO.Path]::IsPathRooted($p)) { $p } else { Join-Path $Cwd $p })
            try { $full = [IO.Path]::GetFullPath($full) } catch { return $false }
            return [string]::Equals($full, [IO.Path]::GetFullPath($ScriptPath), [StringComparison]::OrdinalIgnoreCase)
        }
    }
    $false
}

# Every exit goes through Exit-Run, which records the outcome for the last
# line MAIN's finally block writes (2026-12-08: an elevated run in a second
# window returned without printing anything; cause unknown).
$script:Ended = $null
function Exit-Run([int] $Code, [string] $Outcome) { $script:Ended = "exit $Code ($Outcome)"; exit $Code }
function Stop-Refused([string] $why) { [Console]::Error.WriteLine("REFUSED: $why"); Exit-Run 3 'refused' }

# The run lock: $Path opened exclusively, deleted by Windows when the handle
# closes, also when the process is killed. $null if another process holds it.
function Enter-RunLock([string] $Path) {
    try { return [IO.FileStream]::new($Path, [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None, 1, [IO.FileOptions]::DeleteOnClose) }
    catch [IO.IOException] { return $null }
}

# Runs a native command; returns its exit code, or $null if it threw.
function Invoke-Native([scriptblock] $Run) {
    try {
        $null = & $Run 2>&1
        return [int]$global:LASTEXITCODE
    } catch {
        return $null
    }
}

function Format-Code($Code) { if ($null -eq $Code) { 'an exception' } else { "$Code" } }

# The value of the one "Output Location" field in logman's detail for a
# session, or $null if the response has no such field or more than one.
function Get-OutputLocation([object[]] $Lines) {
    $found = @()
    foreach ($l in $Lines) { if ("$l" -match '^\s*Output Location:\s+(\S.*?)\s*$') { $found += $Matches[1] } }
    if ($found.Count -ne 1) { return $null }
    return $found[0]
}

# Whether two full paths name the same file: normalized and compared whole,
# ignoring case. Never true for a path that is not fully qualified.
function Test-SamePath([string] $A, [string] $B) {
    if (-not ([IO.Path]::IsPathFullyQualified($A) -and [IO.Path]::IsPathFullyQualified($B))) { return $false }
    try { $x = [IO.Path]::GetFullPath($A); $y = [IO.Path]::GetFullPath($B) } catch { return $false }
    return [string]::Equals($x, $y, [StringComparison]::OrdinalIgnoreCase)
}

function New-State([string] $State, [string] $Location, [string] $Note) {
    [pscustomobject]@{ State = $State; Location = $Location; Note = $Note }
}
function Format-State($S) {
    switch ($S.State) {
        'absent' { 'not running' }
        'ours' { "writes $($S.Location)" }
        'other' { "runs and writes $($S.Location)" }
        default { "unknown ($($S.Note))" }
    }
}

# Whether the session $Name is 'absent', runs and writes exactly $Path
# ('ours'), runs and writes another file ('other'), or 'unknown': logman
# failed $Tries times, $PauseMs apart, or its answer has no single full-path
# Output Location field. Only 'ours' is evidence of ownership.
function Get-SessionState([string] $Name, [string] $Path, [int] $Tries = 3, [int] $PauseMs = 1000) {
    $pattern = '^\s*' + [regex]::Escape($Name) + '(\s|$)'
    $note = ''
    for ($i = 1; $i -le $Tries; $i++) {
        if ($i -gt 1) { Start-Sleep -Milliseconds $PauseMs }
        $code = Invoke-Native { $script:nativeOut = @(& logman query -ets) }
        if ($code -ne 0) { $note = "logman query -ets returned $(Format-Code $code), $i of $Tries attempts"; continue }
        if (@($script:nativeOut | Where-Object { "$_" -match $pattern }).Count -eq 0) { return New-State 'absent' }
        $code = Invoke-Native { $script:nativeOut = @(& logman query $Name -ets) }
        if ($code -ne 0) { $note = "logman query $Name -ets returned $(Format-Code $code), $i of $Tries attempts"; continue }
        $loc = Get-OutputLocation $script:nativeOut
        if ($null -eq $loc) { return New-State 'unknown' $null 'logman shows no single Output Location field' }
        if (-not [IO.Path]::IsPathFullyQualified($loc)) { return New-State 'unknown' $loc "the output location is not a full path: $loc" }
        if (Test-SamePath $loc $Path) { return New-State 'ours' $loc }
        return New-State 'other' $loc
    }
    return New-State 'unknown' $null $note
}

function New-Session([string] $Name, [string] $Label, [string] $Path, [scriptblock] $Start, [scriptblock] $Stop) {
    [pscustomobject]@{ Name = $Name; Label = $Label; Path = $Path; Start = $Start; Stop = $Stop; Attempted = $false; Confirmed = $false; StartCode = $null; Outcome = '' }
}

# Resolves every session whose start was attempted, each on its own:
#   not running                       -> accounted for, nothing stopped; if it
#                                        had been confirmed, it ended early
#                                        (Outcome 'ended-early'): resolved, but
#                                        the capture is incomplete;
#   writes this run's file NOW         -> stopped, then required to be gone;
#   anything else (another file, unknown, an error) -> NOT stopped, reported
#                                        unresolved.
# The check is made again right before the stop; no remembered start result
# authorizes a stop. Clean only if every attempted session ends not running.
function Stop-Capture($Sessions) {
    $warn = [System.Collections.Generic.List[string]]::new()
    $info = [System.Collections.Generic.List[string]]::new()
    $clean = $true
    foreach ($s in $Sessions) {
        if (-not $s.Attempted) { continue }
        try {
            $st = Get-SessionState $s.Name $s.Path
            if ($st.State -eq 'absent' -and $s.Confirmed) {
                # Confirmed writing this run's file, gone before the stop: the
                # part file does not cover the run (third review, finding 5).
                $s.Outcome = 'ended-early'
                $warn.Add("$($s.Name): confirmed earlier, but no longer running before the stop: it ended early, so its part file does not cover the whole capture.")
            } elseif ($st.State -eq 'absent') {
                $s.Outcome = 'absent'; $info.Add("$($s.Name): not running; nothing to stop")
            } elseif ($st.State -eq 'ours') {
                $code = Invoke-Native $s.Stop
                $after = Get-SessionState $s.Name $s.Path
                if ($code -eq 0 -and $after.State -eq 'absent') {
                    $s.Outcome = 'stopped'; $info.Add("$($s.Name): stopped; logman no longer lists it")
                } else {
                    $s.Outcome = 'unresolved'; $clean = $false
                    $warn.Add("$($s.Name): the stop returned $(Format-Code $code); afterwards logman: $(Format-State $after). Unresolved.")
                }
            } else {
                $s.Outcome = 'unresolved'; $clean = $false
                $warn.Add("$($s.Name): NOT stopped, because logman does not show it writing $($s.Path): $(Format-State $st). It may be this run's session or another program's; resolve it by hand as the script's header says.")
            }
        } catch {
            $s.Outcome = 'unresolved'; $clean = $false
            $warn.Add("$($s.Name): resolving it failed: $($_.Exception.Message). Unresolved.")
        }
    }
    [pscustomobject]@{ Clean = $clean; Lines = $warn.ToArray(); Info = $info.ToArray() }
}

# Check 5's refusal text, or $null if no such session runs. For a session of
# this script's names it reports the output location logman gives and offers
# a stop command only if that location is, whole, a part file in $Dir.
# Stops nothing.
function Get-BusyRefusal($Sessions, [string] $Dir, [string] $Xperf, [string] $Gpu) {
    $names = @('NT Kernel Logger', $Gpu)
    $busy = @($Sessions | Where-Object { "$_" -match ('^\s*(NT Kernel Logger|' + [regex]::Escape($Gpu) + '|WPR_initiated_\S*)(\s|$)') })
    if ($busy.Count -eq 0) { return $null }
    $why = "a trace session is already running: " + (($busy | ForEach-Object { "$_".Trim() }) -join '; ') + '. Nothing was stopped.'
    $parts = @(if ($Dir -and (Test-Path -LiteralPath $Dir)) { Get-ChildItem -LiteralPath $Dir -File | Where-Object { $_.Name -match '\.(kernel|gpu)\.etl$' } })
    foreach ($n in $names) {
        if (@($busy | Where-Object { "$_" -match ('^\s*' + [regex]::Escape($n) + '(\s|$)') }).Count -eq 0) { continue }
        $code = Invoke-Native { $script:nativeOut = @(& logman query $n -ets) }
        if ($code -ne 0) {
            $note = if ($n -eq 'NT Kernel Logger') { '; without administrator rights the kernel logger cannot be queried' } else { '' }
            $why += "`n${n}: its output location could not be read (logman exit code $(Format-Code $code)$note). Whose it is is unknown; no stop command is given."
            continue
        }
        $loc = Get-OutputLocation $script:nativeOut
        if ($null -eq $loc) {
            $why += "`n${n}: logman's answer has no single Output Location field. Whose it is is unknown; no stop command is given."
            continue
        }
        $mine = @($parts | Where-Object { Test-SamePath $loc $_.FullName })
        if ($mine.Count -gt 0) {
            $stop = if ($n -eq 'NT Kernel Logger') { "& '$Xperf' -stop" } else { "& '$Xperf' -stop $n" }
            $why += "`n${n} writes $($mine[0].FullName), a part file of this script: a leftover of an interrupted run. Check again right before stopping it, then, in an elevated shell:`n$stop`nthen delete that part file."
        } else {
            $why += "`n${n} writes $loc, not a part file of this script; it belongs to something else. Leave it alone."
        }
    }
    return $why
}

# Starts the sessions in order, each marked attempted BEFORE its start runs,
# and confirms each (exit code 0 and logman showing this run's file); then
# writes the ready file (its lines plus the time) and waits $Seconds (a size bound of $LimitBytes per
# part file). A finally block, which also runs after an error or Ctrl+C,
# deletes the ready file and resolves every attempted session (Stop-Capture).
# Prints with Write-Host and Write-Warning; returns Failure, Result and
# StopReason.
function Invoke-Capture($Sessions, [string] $Ready, [string[]] $ReadyContent, [int] $Seconds, [double] $LimitBytes, [string[]] $Instructions) {
    $failure = $null; $result = $null; $stopReason = 'time'
    try {
        foreach ($s in $Sessions) {
            $s.Attempted = $true
            $s.StartCode = Invoke-Native $s.Start
            $st = Get-SessionState $s.Name $s.Path
            Write-Host "$($s.Label) session: start returned $(Format-Code $s.StartCode); logman: $(Format-State $st)"
            if (-not ($s.StartCode -eq 0 -and $st.State -eq 'ours')) { throw "the $($s.Label) session was not confirmed writing $($s.Path)" }
            $s.Confirmed = $true
        }
        Write-Host ('all sessions confirmed: ' + (($Sessions | ForEach-Object { "$($_.Name) writes $($_.Path)" }) -join '; ') + '.')
        Set-Content -LiteralPath $Ready -Value ($ReadyContent + ("ready={0:o}" -f (Get-Date)))
        Write-Host "ready: $Ready"
        foreach ($l in $Instructions) { Write-Host $l }
        $sw = [Diagnostics.Stopwatch]::StartNew()
        Write-Host ("tracing from {0:HH:mm:ss.fff} for $Seconds s (target)" -f (Get-Date))
        while ($sw.Elapsed.TotalSeconds -lt $Seconds) {
            Start-Sleep -Milliseconds 250
            foreach ($s in $Sessions) {
                if ((Test-Path -LiteralPath $s.Path) -and (Get-Item -LiteralPath $s.Path).Length -ge $LimitBytes) { $stopReason = "size ($($s.Path))"; break }
            }
            if ($stopReason -ne 'time') { break }
        }
        Write-Host ("stopping at {0:HH:mm:ss.fff} after {1:N1} s, bound reached: $stopReason" -f (Get-Date), $sw.Elapsed.TotalSeconds)
    } catch {
        $failure = $_.Exception.Message
    } finally {
        try { Remove-Item -LiteralPath $Ready -ErrorAction Stop } catch { if (Test-Path -LiteralPath $Ready) { Write-Warning "could not delete $Ready; the sampler may still see it" } }
        $result = Stop-Capture $Sessions
        $early = @($Sessions | Where-Object { $_.Outcome -eq 'ended-early' } | ForEach-Object { $_.Name })
        if ($early.Count -and $null -eq $failure) { $failure = "$($early -join ' and ') ended before the stop; the capture is incomplete" }
        foreach ($l in $result.Info) { Write-Host $l }
        foreach ($l in $result.Lines) { Write-Warning $l }
        if ($result.Clean -and @($Sessions | Where-Object { $_.Attempted }).Count -gt 0) {
            Write-Host 'every attempted session is accounted for: stopped and no longer listed, or never running'
        }
    }
    [pscustomobject]@{ Failure = $failure; Result = $result; StopReason = $stopReason }
}

# After the capture: merges and deletes the parts only if nothing failed and
# every session is resolved; otherwise keeps the parts, names them and
# returns 4. Returns the exit code; prints its lines.
function Complete-Capture($Failure, $Result, [string] $Kpart, [string] $Gpart, [string] $Etl, $Merge, [string] $StopReason, [scriptblock] $FreeBytes = { [double]::MaxValue }, [double] $ReserveBytes = 0) {
    if ($null -ne $Failure -or -not $Result.Clean) {
        $kept = @($Kpart, $Gpart | Where-Object { Test-Path -LiteralPath $_ })
        $what = @()
        if ($null -ne $Failure) { $what += "the capture failed: $Failure" }
        if (-not $Result.Clean) { $what += 'a session is unresolved (see the warnings above)' }
        [Console]::Error.WriteLine("NOT MERGED: " + ($what -join '; ') + ". Part files kept: " + $(if ($kept.Count) { $kept -join ', ' } else { 'none' }) + '. Nothing was deleted.')
        return 4
    }
    # The merge writes a file about as large as both parts (A9) while they
    # still exist: check the space again now, against their actual size.
    $partBytes = (Get-Item -LiteralPath $Kpart).Length + (Get-Item -LiteralPath $Gpart).Length
    $free = & $FreeBytes
    if ($free -lt $ReserveBytes + $partBytes) {
        [Console]::Error.WriteLine(("NOT MERGED: {0:N1} GB free, {1:N1} GB needed (the reserve plus the parts' {2:N1} GB). Part files kept: {3}, {4}." -f ($free / 1GB), (($ReserveBytes + $partBytes) / 1GB), ($partBytes / 1GB), $Kpart, $Gpart))
        return 4
    }
    $code = Invoke-Native { & $Merge $Kpart $Gpart $Etl }
    if ($code -ne 0 -or -not (Test-Path -LiteralPath $Etl)) {
        [Console]::Error.WriteLine("NOT MERGED: the merge returned $(Format-Code $code). Part files kept: $Kpart, $Gpart.")
        return 4
    }
    Remove-Item -LiteralPath $Kpart, $Gpart
    "wrote {0} ({1:N0} MB); stop reason: {2}" -f $Etl, ((Get-Item -LiteralPath $Etl).Length / 1MB), $StopReason
    return 0
}

# Check 4's requirement in GB: the reserve plus the most the run can hold on
# the drive at once, during the merge: two full parts and a merged file as
# large as both (A9), 4 x -MaxFileMB.
# The size bound (test-6, 2026-12-08): ETW ends a sequential session whose
# file reaches -MaxFile, and the kernel part went from below a 95 % bound to
# the cap between two checks. The bound is the cap minus max(5 %, 768 MB):
# the kernel session's 512 MB of buffers (which can hold data not yet in the
# file) plus 256 MB. A cap whose bound would be under 256 MB is refused.
function Get-SizeMarginMB([int] $CapMB) { [Math]::Max(0.05 * $CapMB, 768) }
function Get-SizeBoundBytes([int] $CapMB) { ($CapMB - (Get-SizeMarginMB $CapMB)) * 1MB }
function Get-CapRefusal([int] $CapMB) {
    if ($CapMB -ge 1024) { return $null }
    "-MaxFileMB $CapMB leaves no room for the size bound: the script stops at the cap minus max(5 %, 768 MB) (the kernel session's 512 MB of buffers plus 256 MB), and the bound must be at least 256 MB; the minimum cap is 1024 MB. Nothing was started."
}
function Get-SpaceNeedGB([int] $MinFreeGB, [int] $MaxFileMB) { $MinFreeGB + 4 * $MaxFileMB / 1024 }

function Get-KernelStartArguments([string] $Part, [int] $CapMB, [switch] $Syscalls, [switch] $CpuSamples) {
    $flags = 'PROC_THREAD+LOADER+CSWITCH+DISK_IO+DISK_IO_INIT+FILE_IO+FILE_IO_INIT+VIRT_ALLOC'
    if ($Syscalls) { $flags += '+SYSCALL' }
    if ($CpuSamples) { $flags += '+PROFILE+DISPATCHER' }
    '-on', $flags, '-f', $Part, '-MaxFile', $CapMB, '-FileMode', 'Sequential', '-BufferSize', 1024, '-MinBuffers', 64, '-MaxBuffers', 512
    if ($CpuSamples) { '-stackwalk', 'Profile' }
}

# ---------------------------------------------------------------------------
# MAIN

# The whole of MAIN runs in one try block. Its finally block writes the last
# stdout line, "trace-admin ended: exit N (outcome)", whatever the path:
# refusal, checks only, merged, not merged, an unexpected error (caught
# below: message on stderr, exit 1) or an interruption such as Ctrl+C
# (exit 5). Only a killed process or a closed window ends
# without it. [Console]::Out, since pipeline output fails while stopping.
try {
    $gpuSession = 'crossings-gpu'
    $gpuProvider = '802ec45a-1e99-4b83-9920-87c98277ba9d:0x0C008003:5'
    if (-not (Test-FileStart ([Environment]::GetCommandLineArgs()) $PSCommandPath ([Environment]::CurrentDirectory))) {
        Stop-Refused "start this script as its own process: pwsh -NoProfile -File trace-admin.ps1 ... (an interrupted run ends its process with exit 5, which would close an interactive shell). Nothing was started."
    }
    $why = Get-CapRefusal $MaxFileMB
    if ($null -ne $why) { Stop-Refused $why }
    if ($TestWaitSeconds -gt 0) { "test wait: $TestWaitSeconds s"; Start-Sleep -Seconds $TestWaitSeconds }

    # 0. The run lock, before any check and held until the merge is done (third
    # review, finding 1): two invocations, even with the same tag, could both
    # pass checks 3 and 5; the loser's cleanup would then see the winner's
    # session writing the same part file as its own, stop it and delete its
    # ready file. One lock for all tags, since the kernel logger allows only one
    # capture at a time anyway.
    $dir = Join-Path $env:TEMP 'crossing-rates'
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $lock = Enter-RunLock (Join-Path $dir 'trace-admin.lock')
    if ($null -eq $lock) { Stop-Refused "another trace-admin run holds $(Join-Path $dir 'trace-admin.lock'); wait for it to end. Nothing was checked or started." }

    # 2. xperf
    if (-not (Test-Path -LiteralPath $XperfPath -PathType Leaf)) { Stop-Refused "xperf.exe not found at $XperfPath" }
    $ver = (Get-Item -LiteralPath $XperfPath).VersionInfo.ProductVersion
    if ($ver -notlike '10.0.*') { Stop-Refused "unexpected xperf version $ver" }

    # 3. output files
    $etl = Join-Path $dir "$Tag.etl"
    $kpart = Join-Path $dir "$Tag.kernel.etl"
    $gpart = Join-Path $dir "$Tag.gpu.etl"
    $ready = Join-Path $dir "$Tag.ready"
    foreach ($p in $etl, $kpart, $gpart, $ready) { if (Test-Path -LiteralPath $p) { Stop-Refused "$p already exists" } }

    # 4. free space
    $drive = (Get-Item -LiteralPath $env:TEMP).PSDrive
    $freeGB = $drive.Free / 1GB
    $needGB = Get-SpaceNeedGB $MinFreeGB $MaxFileMB
    if ($freeGB -lt $needGB) { Stop-Refused ("{0:N1} GB free on {1}:, {2:N1} GB needed" -f $freeGB, $drive.Name, $needGB) }

    # 5. running sessions
    $code = Invoke-Native { $script:nativeOut = @(& logman query -ets) }
    if ($code -ne 0) { Stop-Refused "logman query -ets failed with exit code $(Format-Code $code)" }
    $sessions = @($script:nativeOut)
    if ($TestSessionList) { $sessions += @(Get-Content -LiteralPath $TestSessionList) }
    $why = Get-BusyRefusal $sessions $dir $XperfPath $gpuSession
    if ($null -ne $why) { Stop-Refused $why }

    # 6. elevation
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    if (-not ([Security.Principal.WindowsPrincipal]::new($id)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { Stop-Refused 'this shell is not elevated' }

    $freeMemGB = (Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1MB
    $kernelArgs = @(Get-KernelStartArguments $kpart $MaxFileMB -Syscalls:$Syscalls -CpuSamples:$CpuSamples)
    "checks passed: xperf $ver; {0:N1} GB free on {1}:; {2:N1} GB physical memory free; no kernel, crossings-gpu or WPR session running; elevated" -f $freeGB, $drive.Name, $freeMemGB
    "kernel flags: $($kernelArgs[1])"
    "GPU provider: $gpuProvider"
    if ($CheckOnly) { 'CheckOnly: nothing started.'; $lock.Dispose(); Exit-Run 0 'checks only' }

    $k = New-Session 'NT Kernel Logger' 'kernel' $kpart { & $XperfPath @kernelArgs } { & $XperfPath -stop }
    $g = New-Session $gpuSession 'GPU' $gpart { & $XperfPath -start $gpuSession -on $gpuProvider -f $gpart -MaxFile $MaxFileMB -FileMode Sequential -BufferSize 1024 -MinBuffers 16 -MaxBuffers 128 } { & $XperfPath -stop $gpuSession }
    $instructions = @(
        "If this window is closed before the end, the sessions keep running. In an elevated shell, check with"
        "  logman query `"NT Kernel Logger`" -ets   and   logman query $gpuSession -ets"
        "whether a session's Output Location is exactly $kpart or $gpart. Only if it is, and right after that check, stop it with"
        "  & '$XperfPath' -stop   (the kernel logger; stops whichever kernel logger runs)   or   & '$XperfPath' -stop $gpuSession"
        "then delete the part files. A session that writes anything else is not this run's: leave it."
    )
    $readyContent = @("tag=$Tag", "kernel=$kpart", "gpu=$gpart")
    $cap = Invoke-Capture @($k, $g) $ready $readyContent $Seconds (Get-SizeBoundBytes $MaxFileMB) $instructions

    $merge = { & $XperfPath -merge @args }
    $freeNow = { (Get-PSDrive -Name $drive.Name).Free }
    $out = @(Complete-Capture $cap.Failure $cap.Result $kpart $gpart $etl $merge $cap.StopReason $freeNow ($MinFreeGB * 1GB))
    $out | Select-Object -SkipLast 1
    $lock.Dispose()
    Exit-Run $out[-1] $(if ($out[-1] -eq 0) { 'merged' } else { 'not merged' })
} catch {
    [Console]::Error.WriteLine("ERROR: $($_.Exception.Message) (line $($_.InvocationInfo.ScriptLineNumber))")
    $script:Ended = 'exit 1 (error)'
    exit 1
} finally {
    # An interruption (Ctrl+C) runs no catch block, only this finally, and
    # pwsh then exits with 0 (test-8, 2026-12-08). So no recorded outcome
    # means interrupted: write the line, then end the process with 5.
    $interrupted = $null -eq $script:Ended
    if ($interrupted) { $script:Ended = 'exit 5 (interrupted, for example by Ctrl+C)' }
    [Console]::Out.WriteLine("trace-admin ended: $script:Ended")
    [Console]::Out.Flush()
    if ($interrupted) { [Environment]::Exit(5) }
}
