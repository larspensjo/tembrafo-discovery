# trace-admin.tests.ps1 - tests trace-admin.ps1's start, resolution, merge
# and check-5 logic WITHOUT administrator rights and without starting
# anything: it loads only the script's functions (from its syntax tree, so the
# main part never runs) and runs them against a mocked logman and xperf. Run:
#   pwsh -NoProfile -File trace-admin.tests.ps1
# Exit code 0 when every case passes. Writes only to a new folder under %TEMP%,
# deleted at the end.
param([string] $Script = "$PSScriptRoot\trace-admin.ps1")
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$ast = [System.Management.Automation.Language.Parser]::ParseFile($Script, [ref]$null, [ref]$null)
foreach ($f in $ast.FindAll({ $args[0] -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $false)) {
    Invoke-Expression $f.Extent.Text
}
$global:RealState = ${function:Get-SessionState}

$tmp = Join-Path $env:TEMP ("trace-admin-tests-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
$kpart = Join-Path $tmp 't.kernel.etl'; $gpart = Join-Path $tmp 't.gpu.etl'; $etl = Join-Path $tmp 't.etl'
$ready = Join-Path $tmp 't.ready'
$failed = 0
function Check([string] $name, [bool] $ok, [string] $detail = '') {
    if ($ok) { "pass  $name" } else { "FAIL  $name  $detail"; $script:failed++ }
}

# Inspect the argument builder through the function-only harness. The stub
# leaves every comparison red when testing against the old script.
if (-not (Get-Command Get-KernelStartArguments -CommandType Function -ErrorAction SilentlyContinue)) {
    function Get-KernelStartArguments([string] $Part, [int] $CapMB, [switch] $Syscalls, [switch] $CpuSamples) {}
}
$base = 'PROC_THREAD+LOADER+CSWITCH+DISK_IO+DISK_IO_INIT+FILE_IO+FILE_IO_INIT+VIRT_ALLOC'
$tail = @('-f', $kpart, '-MaxFile', '2048', '-FileMode', 'Sequential', '-BufferSize', '1024', '-MinBuffers', '64', '-MaxBuffers', '512')
foreach ($case in @(
    @{ Name = 'default'; Flags = $base; Stack = @(); Switches = @{} }
    @{ Name = '-Syscalls'; Flags = "$base+SYSCALL"; Stack = @(); Switches = @{ Syscalls = $true } }
    @{ Name = '-CpuSamples'; Flags = "$base+PROFILE+DISPATCHER"; Stack = @('-stackwalk', 'Profile'); Switches = @{ CpuSamples = $true } }
    @{ Name = '-CpuSamples -Syscalls'; Flags = "$base+SYSCALL+PROFILE+DISPATCHER"; Stack = @('-stackwalk', 'Profile'); Switches = @{ CpuSamples = $true; Syscalls = $true } }
)) {
    $switches = $case.Switches
    $actual = @(Get-KernelStartArguments $kpart 2048 @switches | ForEach-Object { [string] $_ })
    $expected = @('-on', $case.Flags) + $tail + $case.Stack
    Check "kernel start $($case.Name): flags" ($actual.Count -gt 1 -and $actual[1] -ceq $case.Flags)
    Check "kernel start $($case.Name): argument list" ((ConvertTo-Json -Compress -InputObject $actual) -ceq (ConvertTo-Json -Compress -InputObject $expected))
}

# $PROFILE is an automatic variable: a parameter or variable of that name in
# the script would shadow it, and if a binding were ever missed it would be a
# non-empty string, so true (orchestration session's read, 2026-12-10). The
# script must declare and read nothing named Profile, in any case.
$profileNames = @($ast.FindAll({
    param($node)
    ($node -is [System.Management.Automation.Language.VariableExpressionAst] -and $node.VariablePath.UserPath -ieq 'Profile') -or
        ($node -is [System.Management.Automation.Language.CommandParameterAst] -and $node.ParameterName -ieq 'Profile')
}, $true) | ForEach-Object { "line $($_.Extent.StartLineNumber): $($_.Extent.Text)" })
Check 'no parameter or variable named Profile in the script' ($profileNames.Count -eq 0) ($profileNames -join '; ')

# Check the start block passed to the kernel session without running the script.
$kernelSessions = @($ast.FindAll({
    param($node)
    $node -is [System.Management.Automation.Language.CommandAst] -and
        $node.GetCommandName() -eq 'New-Session' -and
        $node.CommandElements.Count -ge 5 -and
        $node.CommandElements[1] -is [System.Management.Automation.Language.StringConstantExpressionAst] -and
        $node.CommandElements[1].Value -eq 'NT Kernel Logger'
}, $false))
$usesKernelArgs = $false
if ($kernelSessions.Count -eq 1) {
    $start = $kernelSessions[0].CommandElements[4]
    if ($start -is [System.Management.Automation.Language.ScriptBlockExpressionAst] -and
        $null -ne $start.ScriptBlock.EndBlock -and $start.ScriptBlock.EndBlock.Statements.Count -eq 1) {
        $pipeline = $start.ScriptBlock.EndBlock.Statements[0]
        if ($pipeline -is [System.Management.Automation.Language.PipelineAst] -and $pipeline.PipelineElements.Count -eq 1) {
            $command = $pipeline.PipelineElements[0]
            if ($command -is [System.Management.Automation.Language.CommandAst] -and
                $command.InvocationOperator -eq [System.Management.Automation.Language.TokenKind]::Ampersand -and
                $command.CommandElements.Count -eq 2) {
                $path, $arguments = $command.CommandElements
                $usesKernelArgs = $path -is [System.Management.Automation.Language.VariableExpressionAst] -and
                    $path.VariablePath.UserPath -eq 'XperfPath' -and -not $path.Splatted -and
                    $arguments -is [System.Management.Automation.Language.VariableExpressionAst] -and
                    $arguments.VariablePath.UserPath -eq 'kernelArgs' -and $arguments.Splatted
            }
        }
    }
}
Check 'kernel session start calls xperf with the kernel argument array' $usesKernelArgs

# A mocked logman. $global:Running maps a running session's name to the
# output location logman shows for it ($null: no Output Location line);
# $global:Raw maps a name to a whole detail answer instead; $global:Fail is
# the number of calls still to fail; $global:Denied names sessions whose
# detail is refused. Every call is logged, and so is every mocked xperf call.
$global:Log = [System.Collections.Generic.List[string]]::new()
function global:logman {
    $global:Log.Add("logman $args")
    if ($global:Fail -gt 0) { $global:Fail--; $global:LASTEXITCODE = -2147020696; return @('Error: 0x80071068') }
    if ($args[0] -eq 'query' -and $args[1] -eq '-ets') {
        $global:LASTEXITCODE = 0
        return @('Data Collector Set                      Type                          Status', ('-' * 79)) + @($global:Running.Keys | ForEach-Object { "$_".PadRight(40) + 'Trace                         Running' })
    }
    $n = $args[1]
    if ($global:Denied -contains $n) { $global:LASTEXITCODE = 5; return @('Access is denied.') }
    if ($global:Raw.ContainsKey($n)) { $global:LASTEXITCODE = 0; return $global:Raw[$n] }
    if ($global:Running.ContainsKey($n)) {
        $global:LASTEXITCODE = 0
        $d = @("Name:                 $n", 'Status:               Running', 'Root Path:            %systemdrive%\PerfLogs')
        if ($null -ne $global:Running[$n]) { $d += "Output Location:      $($global:Running[$n])" }
        return $d + 'File Mode:            File'
    }
    $global:LASTEXITCODE = -2144337918; return @('Data Collector Set was not found.')
}
function Reset([hashtable] $running = @{}, [int] $fail = 0, [string[]] $denied = @(), [hashtable] $raw = @{}) {
    $global:Running = $running; $global:Fail = $fail; $global:Denied = $denied; $global:Raw = $raw
    $global:Log.Clear()
}
# A stop that removes the session and returns $code; a start that registers
# the session writing $path (unless $path is '-') and returns $code.
function Stopper([string] $name, [int] $code = 0) { { $global:Log.Add("xperf stop $name"); $global:Running.Remove($name); $global:LASTEXITCODE = $code }.GetNewClosure() }
function Starter([string] $name, [string] $path, [int] $code = 0) { { $global:Log.Add("xperf start $name"); if ($path -ne '-') { $global:Running[$name] = $path }; $global:LASTEXITCODE = $code }.GetNewClosure() }
function Sess([string] $name, [string] $path, [scriptblock] $start, [scriptblock] $stop, [bool] $attempted = $true) {
    $s = New-Session $name $name $path $start $stop; $s.Attempted = $attempted; $s
}
function Stopped([string] $name) { $global:Log -contains "xperf stop $name" }

# --- Get-SessionState: the Output Location field, compared whole.

Reset -running @{ 'crossings-gpu' = $gpart }
Check 'A. exact path: ours' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'ours')
Reset -running @{ 'crossings-gpu' = "$gpart.other.etl" }
Check 'B. extended filename: other' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'other')
Reset -raw @{ 'crossings-gpu' = @('Name:                 crossings-gpu', "Root Path:            $gpart", 'Output Location:      C:\elsewhere\x.etl') } -running @{ 'crossings-gpu' = 'x' }
Check 'C1. expected path in another field: other' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'other')
Reset -raw @{ 'crossings-gpu' = @('Name:                 crossings-gpu', "Description:          writes $gpart") } -running @{ 'crossings-gpu' = 'x' }
Check 'C2. no Output Location field, path elsewhere: unknown' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'unknown')
Reset -raw @{ 'crossings-gpu' = @("Output Location:      $gpart", 'Output Location:      C:\b.etl') } -running @{ 'crossings-gpu' = 'x' }
Check 'D. two Output Location fields: unknown' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'unknown')
Reset -running @{ 'crossings-gpu' = '%TEMP%\crossing-rates\t.gpu.etl' }
Check 'E. location not a full path: unknown' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'unknown')
Reset -running @{ 'crossings-gpu' = $gpart.ToUpper() + '   ' }
Check 'F. other case, trailing spaces: ours' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'ours')
Reset
Check 'G. not listed: absent' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'absent')
Reset -fail 99
$st = Get-SessionState 'crossings-gpu' $gpart 3 0
Check 'H. logman fails three times: unknown, three attempts' ($st.State -eq 'unknown' -and @($global:Log | Where-Object { $_ -eq 'logman query -ets' }).Count -eq 3) "$($st.State)"
Reset -running @{ 'crossings-gpu-old' = $gpart }
Check 'I. similar name only: absent' ((Get-SessionState 'crossings-gpu' $gpart 1 0).State -eq 'absent')

# --- Stop-Capture: stop only what is shown to be this run's, right now.

# 1. The GPU stop throws: the kernel is still resolved and stopped; unclean.
Reset -running @{ 'crossings-gpu' = $gpart; 'NT Kernel Logger' = $kpart }
$g = Sess 'crossings-gpu' $gpart $null { $global:Log.Add('xperf stop crossings-gpu'); throw 'xperf could not be run' }
$k = Sess 'NT Kernel Logger' $kpart $null (Stopper 'NT Kernel Logger')
$r = Stop-Capture @($g, $k)
Check '1. GPU stop throws: kernel still stopped' ((Stopped 'NT Kernel Logger') -and $k.Outcome -eq 'stopped') ($global:Log -join ' | ')
Check '1. GPU stop throws: unclean' (-not $r.Clean)

# 2. logman fails throughout: nothing stopped (review P1-1), unresolved.
Reset -running @{ 'NT Kernel Logger' = $kpart } -fail 99
$k = Sess 'NT Kernel Logger' $kpart $null (Stopper 'NT Kernel Logger')
$r = Stop-Capture @($k)
Check '2. logman fails: not stopped' (-not (Stopped 'NT Kernel Logger')) ($global:Log -join ' | ')
Check '2. logman fails: unclean, unresolved' ((-not $r.Clean) -and $k.Outcome -eq 'unresolved')

# 3. A stop returns 1 (and the session is gone anyway): unclean.
Reset -running @{ 'NT Kernel Logger' = $kpart }
$r = Stop-Capture @((Sess 'NT Kernel Logger' $kpart $null (Stopper 'NT Kernel Logger' 1)))
Check '3. stop returns 1: unclean' (-not $r.Clean) ($r.Lines -join ' | ')

# 4. The stop returns 0 but the session still writes this run's file: unclean.
Reset -running @{ 'NT Kernel Logger' = $kpart }
$r = Stop-Capture @((Sess 'NT Kernel Logger' $kpart $null { $global:Log.Add('xperf stop NT Kernel Logger'); $global:LASTEXITCODE = 0 }))
Check '4. still running after stop: unclean' (-not $r.Clean) ($r.Lines -join ' | ')

# 5. A session of the same name writes another file: not stopped, unresolved.
Reset -running @{ 'crossings-gpu' = 'C:\elsewhere\x.etl' }
$g = Sess 'crossings-gpu' $gpart $null (Stopper 'crossings-gpu')
$r = Stop-Capture @($g)
Check '5. same name, other file: not stopped, unclean' ((-not (Stopped 'crossings-gpu')) -and -not $r.Clean -and $g.Outcome -eq 'unresolved') ($global:Log -join ' | ')

# 6. Two transient failures, then the session is shown ours: stopped, clean.
Reset -running @{ 'crossings-gpu' = $gpart } -fail 2
$r = Stop-Capture @((Sess 'crossings-gpu' $gpart $null (Stopper 'crossings-gpu')))
Check '6. two transient failures, then stopped: clean' ($r.Clean -and (Stopped 'crossings-gpu')) ($r.Lines -join ' | ')

# 7. Both ours: both stopped, clean.
Reset -running @{ 'crossings-gpu' = $gpart; 'NT Kernel Logger' = $kpart }
$r = Stop-Capture @((Sess 'NT Kernel Logger' $kpart $null (Stopper 'NT Kernel Logger')), (Sess 'crossings-gpu' $gpart $null (Stopper 'crossings-gpu')))
Check '7. both stopped and gone: clean' ($r.Clean -and (Stopped 'NT Kernel Logger') -and (Stopped 'crossings-gpu')) ($r.Lines -join ' | ')

# 8. A session never attempted is neither queried nor stopped, even if a
# session of its name writes its file.
Reset -running @{ 'crossings-gpu' = $gpart }
$r = Stop-Capture @((Sess 'crossings-gpu' $gpart $null (Stopper 'crossings-gpu') $false))
Check '8. not attempted: not queried, not stopped' ((-not (Stopped 'crossings-gpu')) -and $global:Log.Count -eq 0 -and $r.Clean) ($global:Log -join ' | ')

# 9. The review's P1-1 case: the start returned 1, logman cannot tell.
Reset -running @{ 'crossings-gpu' = 'C:\competing\run.etl' } -fail 99
$g = Sess 'crossings-gpu' $gpart $null (Stopper 'crossings-gpu'); $g.StartCode = 1
$r = Stop-Capture @($g)
Check '9. failed start, logman unknown: not stopped, unresolved' ((-not (Stopped 'crossings-gpu')) -and $g.Outcome -eq 'unresolved' -and -not $r.Clean) ($global:Log -join ' | ')

# 10. Replacement: the start returned 0, but at cleanup the name writes
# another file. A remembered start result does not authorize the stop.
Reset -running @{ 'crossings-gpu' = 'C:\replacement\other.etl' }
$g = Sess 'crossings-gpu' $gpart $null (Stopper 'crossings-gpu'); $g.StartCode = 0
$r = Stop-Capture @($g)
Check '10. replaced session: not stopped' ((-not (Stopped 'crossings-gpu')) -and -not $r.Clean) ($global:Log -join ' | ')

# 11. Attempted but not running (the start failed cleanly): clean, no stop.
Reset
$g = Sess 'crossings-gpu' $gpart $null (Stopper 'crossings-gpu'); $g.StartCode = 1
$r = Stop-Capture @($g)
Check '11. attempted, not running: clean, not stopped' ($r.Clean -and $g.Outcome -eq 'absent' -and -not (Stopped 'crossings-gpu'))

# --- Invoke-Capture: interruption, failed starts, a whole run.

function Capture($k, $g) { Invoke-Capture @($k, $g) $ready @('tag=t') 0 1GB @() 6>$null 3>$null }
function Interrupt([int] $at) {
    $global:Calls = 0; $global:ThrowAt = $at
    Set-Item function:Get-SessionState -Value { $global:Calls++; if ($global:Calls -eq $global:ThrowAt) { throw 'interrupted' }; & $global:RealState @args }
}
function Restore { Set-Item function:Get-SessionState -Value $global:RealState }

# 12. P1-2: verification interrupted right after the kernel start.
Reset; Interrupt 1
$k = Sess 'NT Kernel Logger' $kpart (Starter 'NT Kernel Logger' $kpart) (Stopper 'NT Kernel Logger') $false
$g = Sess 'crossings-gpu' $gpart (Starter 'crossings-gpu' $gpart) (Stopper 'crossings-gpu') $false
$c = Capture $k $g; Restore
Check '12. interrupted after kernel start: kernel stopped' ((Stopped 'NT Kernel Logger') -and $k.Outcome -eq 'stopped') ($global:Log -join ' | ')
Check '12. interrupted after kernel start: GPU never attempted, failure set' ((-not $g.Attempted) -and $null -ne $c.Failure)

# 13. P1-2: verification interrupted right after the GPU start.
Reset; Interrupt 2
$k = Sess 'NT Kernel Logger' $kpart (Starter 'NT Kernel Logger' $kpart) (Stopper 'NT Kernel Logger') $false
$g = Sess 'crossings-gpu' $gpart (Starter 'crossings-gpu' $gpart) (Stopper 'crossings-gpu') $false
$c = Capture $k $g; Restore
Check '13. interrupted after GPU start: both stopped, clean' ((Stopped 'NT Kernel Logger') -and (Stopped 'crossings-gpu') -and $c.Result.Clean -and $null -ne $c.Failure) ($global:Log -join ' | ')

# 14. P1-1 through the whole flow: a competing kernel logger makes our start
# fail; it is not stopped, and the GPU session is never started.
Reset -running @{ 'NT Kernel Logger' = 'C:\competing\kernel.etl' }
$k = Sess 'NT Kernel Logger' $kpart (Starter 'NT Kernel Logger' '-' 1) (Stopper 'NT Kernel Logger') $false
$g = Sess 'crossings-gpu' $gpart (Starter 'crossings-gpu' $gpart) (Stopper 'crossings-gpu') $false
$c = Capture $k $g
Check '14. competing kernel logger: not stopped, unresolved' ((-not (Stopped 'NT Kernel Logger')) -and $k.Outcome -eq 'unresolved' -and -not $c.Result.Clean) ($global:Log -join ' | ')
Check '14. competing kernel logger: GPU not started' (-not (Stopped 'crossings-gpu') -and -not ($global:Log -contains 'xperf start crossings-gpu'))

# 15. A whole clean run: both confirmed, the ready file written and deleted,
# both stopped, and the success line printed.
Reset
$k = Sess 'NT Kernel Logger' $kpart (Starter 'NT Kernel Logger' $kpart) (Stopper 'NT Kernel Logger') $false
$g = Sess 'crossings-gpu' $gpart (Starter 'crossings-gpu' $gpart) (Stopper 'crossings-gpu') $false
$host6 = @(Invoke-Capture @($k, $g) $ready @('tag=t') 0 1GB @() 6>&1 3>$null)
$c = $host6[-1]
Check '15. clean run: no failure, clean, ready file gone' ($null -eq $c.Failure -and $c.Result.Clean -and -not (Test-Path $ready)) "$($c.Failure)"
Check '15. clean run: success line printed' (@($host6 | Where-Object { "$_" -match 'accounted for' }).Count -eq 1)

# 16. A session left unresolved: no success line.
Reset
$k = Sess 'NT Kernel Logger' $kpart (Starter 'NT Kernel Logger' $kpart) (Stopper 'NT Kernel Logger') $false
$g = Sess 'crossings-gpu' $gpart (Starter 'crossings-gpu' 'C:\elsewhere\g.etl') (Stopper 'crossings-gpu') $false
$host6 = @(Invoke-Capture @($k, $g) $ready @('tag=t') 0 1GB @() 6>&1 3>$null)
Check '16. GPU unresolved: no success line, GPU not stopped' ((@($host6 | Where-Object { "$_" -match 'accounted for' }).Count -eq 0) -and -not (Stopped 'crossings-gpu') -and (Stopped 'NT Kernel Logger'))

# --- Complete-Capture: no merge and no deletion unless resolved.

function Parts { Set-Content -LiteralPath $kpart 'k'; Set-Content -LiteralPath $gpart 'g'; Remove-Item -LiteralPath $etl -ErrorAction SilentlyContinue }
$global:Merged = 0
$merge = { $global:Merged++; Set-Content -LiteralPath $args[2] 'm'; $global:LASTEXITCODE = 0 }

Parts; $global:Merged = 0
$code = (@(Complete-Capture $null ([pscustomobject]@{ Clean = $false }) $kpart $gpart $etl $merge 'time' 2>$null))[-1]
Check '17. unresolved: exit 4, no merge, parts kept' (($code -eq 4) -and $global:Merged -eq 0 -and (Test-Path $kpart) -and (Test-Path $gpart)) "$code"

Parts; $global:Merged = 0
$code = (@(Complete-Capture 'the GPU session was not confirmed' ([pscustomobject]@{ Clean = $true }) $kpart $gpart $etl $merge 'time' 2>$null))[-1]
Check '18. failed start: exit 4, no merge, parts kept' (($code -eq 4) -and $global:Merged -eq 0 -and (Test-Path $kpart) -and (Test-Path $gpart)) "$code"

Parts
$code = (@(Complete-Capture $null ([pscustomobject]@{ Clean = $true }) $kpart $gpart $etl { $global:LASTEXITCODE = 1 } 'time' 2>$null))[-1]
Check '19. merge fails: exit 4, parts kept' (($code -eq 4) -and (Test-Path $kpart) -and (Test-Path $gpart)) "$code"

Parts; $global:Merged = 0
$code = (@(Complete-Capture $null ([pscustomobject]@{ Clean = $true }) $kpart $gpart $etl $merge 'time'))[-1]
Check '20. clean: merged, parts deleted, exit 0' (($code -eq 0) -and $global:Merged -eq 1 -and -not (Test-Path $kpart) -and -not (Test-Path $gpart)) "$code"

# --- Get-BusyRefusal (check 5): a stop command only for a session whose
# Output Location is, whole, this script's part file.

$X = 'C:\xperf.exe'
Remove-Item -LiteralPath $etl -ErrorAction SilentlyContinue
Set-Content -LiteralPath $kpart 'k'; Remove-Item -LiteralPath $gpart -ErrorAction SilentlyContinue
$kline = 'NT Kernel Logger                        Trace                         Running'
$gline = 'crossings-gpu                           Trace                         Running'

Reset -denied @('NT Kernel Logger')
$why = Get-BusyRefusal @($kline) $tmp $X 'crossings-gpu'
Check '21. kernel logger unqueryable: refuses, no stop command' ($null -ne $why -and $why -notmatch '-stop') $why

Reset -running @{ 'NT Kernel Logger' = 'C:\someone\else.etl' }
$why = Get-BusyRefusal @($kline) $tmp $X 'crossings-gpu'
Check '22. kernel logger elsewhere + stale part: no stop command' ($why -notmatch '-stop' -and $why -match 'belongs to something else') $why

Reset -running @{ 'NT Kernel Logger' = "$kpart.other.etl" }
$why = Get-BusyRefusal @($kline) $tmp $X 'crossings-gpu'
Check '23. kernel logger writes an extended filename: no stop command' ($why -notmatch '-stop') $why

Reset -running @{ 'NT Kernel Logger' = $null }
$why = Get-BusyRefusal @($kline) $tmp $X 'crossings-gpu'
Check '24. no Output Location field: unknown, no stop command' ($why -notmatch '-stop' -and $why -match 'no single Output Location') $why

Reset -running @{ 'NT Kernel Logger' = $kpart }
$why = Get-BusyRefusal @($kline) $tmp $X 'crossings-gpu'
Check '25. kernel logger writes our part: stop command given' ($why -match [regex]::Escape("& '$X' -stop") -and $why -match 'leftover') $why

Set-Content -LiteralPath $gpart 'g'
Reset -running @{ 'crossings-gpu' = $gpart }
$why = Get-BusyRefusal @($gline) $tmp $X 'crossings-gpu'
Check '26. gpu writes our part: its stop command only' ($why -match [regex]::Escape("-stop crossings-gpu") -and $why -notmatch "-stop`n") $why

Reset
$why = Get-BusyRefusal @('WPR_initiated_WprApp_WPR System Collector  Trace  Running') $tmp $X 'crossings-gpu'
Check '27. WPR session: refused, no stop command' ($null -ne $why -and $why -notmatch '-stop') $why

Reset
$why = Get-BusyRefusal @('crossings-gpu-old  Trace  Running', 'EventLog-System  Trace  Running') $tmp $X 'crossings-gpu'
Check '28. unrelated sessions: no refusal' ($null -eq $why) $why

# --- Third review, 2026-12-08.

# 29. Finding 5: the kernel session is confirmed, then ends while the GPU
# session runs on. The capture is incomplete: a failure, so no merge.
Reset
$k = Sess 'NT Kernel Logger' $kpart (Starter 'NT Kernel Logger' $kpart) (Stopper 'NT Kernel Logger') $false
$g = Sess 'crossings-gpu' $gpart { $global:Log.Add('xperf start crossings-gpu'); $global:Running['crossings-gpu'] = $gpart; $global:Running.Remove('NT Kernel Logger'); $global:LASTEXITCODE = 0 } (Stopper 'crossings-gpu') $false
$c = Capture $k $g
Check '29. confirmed kernel session ends early: capture failed' ($null -ne $c.Failure -and "$($c.Failure)" -match 'ended before') "failure: $($c.Failure); outcome: $($k.Outcome)"
Parts; $global:Merged = 0
$code = (@(Complete-Capture $c.Failure $c.Result $kpart $gpart $etl $merge 'time' 2>$null))[-1]
Check '29. ended early: exit 4, no merge, parts kept' (($code -eq 4) -and $global:Merged -eq 0 -and (Test-Path $kpart) -and (Test-Path $gpart)) "$code"

# 30. Finding 6: check 4 budgets two full parts plus a merged file as large
# as both, on top of the reserve: 20 GB + 4 x 2 GB.
Check '30. space need: reserve + two parts + their merge' ((Get-SpaceNeedGB 20 2048) -eq 28) "$(Get-SpaceNeedGB 20 2048)"

# 31. Finding 6: right before the merge, free space below the reserve plus
# the parts' size: no merge, parts kept, exit 4.
Parts; $global:Merged = 0
$code = (@(Complete-Capture $null ([pscustomobject]@{ Clean = $true }) $kpart $gpart $etl $merge 'time' { 1MB } 20GB 2>$null))[-1]
Check '31. too little space at merge time: exit 4, no merge, parts kept' (($code -eq 4) -and $global:Merged -eq 0 -and (Test-Path $kpart) -and (Test-Path $gpart)) "$code"
Parts; $global:Merged = 0
$code = (@(Complete-Capture $null ([pscustomobject]@{ Clean = $true }) $kpart $gpart $etl $merge 'time' { 100GB } 20GB))[-1]
Check '31. enough space at merge time: merged' (($code -eq 0) -and $global:Merged -eq 1) "$code"

# 32. Finding 1: while another invocation holds the run lock, a second one
# (here with -CheckOnly) refuses before any check, whatever its tag. Run as
# a child process with TEMP pointed at a new folder.
function Invoke-Script([string[]] $ScriptArgs, [scriptblock] $During = {}) {
    $root = Join-Path $tmp ("run-" + [guid]::NewGuid().ToString('N'))
    $d = Join-Path $root 'crossing-rates'; New-Item -ItemType Directory -Path $d | Out-Null
    $held = & $During $d
    $old = $env:TEMP; $env:TEMP = $root; $env:TMP = $root
    try { $text = (& pwsh -NoProfile -File $Script @ScriptArgs 2>&1 | Out-String); $exit = $LASTEXITCODE }
    finally { $env:TEMP = $old; $env:TMP = $old; if ($held) { $held.Dispose() } }
    [pscustomobject]@{ Text = $text; Exit = $exit; Dir = $d }
}
$r = Invoke-Script @('-Tag', 't', '-Seconds', '10', '-CheckOnly', '-XperfPath', 'C:\no-such-xperf.exe') { param($d) [IO.File]::Open((Join-Path $d 'trace-admin.lock'), 'OpenOrCreate', 'ReadWrite', 'None') }
Check '32. run lock held by another invocation: refused first' ($r.Exit -eq 3 -and $r.Text -match 'another trace-admin run') "$($r.Exit): $($r.Text)"

# 33. Finding 1: without a competing run the lock is taken and released
# (the run goes on to check 2 here), and no lock file is left behind.
$r = Invoke-Script @('-Tag', 't', '-Seconds', '10', '-CheckOnly', '-XperfPath', 'C:\no-such-xperf.exe')
Check '33. lock free: later check refuses, no lock file left' ($r.Exit -eq 3 -and $r.Text -match 'xperf.exe not found' -and -not (Test-Path (Join-Path $r.Dir 'trace-admin.lock'))) "$($r.Exit): $($r.Text)"

# --- 2026-12-08, an elevated run in a second window returned to the prompt
# without printing anything (owner: no Ctrl+C); the cause is not known. Every
# invocation must now end with a last stdout line stating its outcome and
# exit code, so such a run can be read afterwards. Stdout is captured apart
# from stderr here, since the refusal and error lines go to stderr.
function Invoke-ScriptStdout([string[]] $ScriptArgs, [scriptblock] $During = {}, [string] $TempOverride) {
    $root = Join-Path $tmp ("run-" + [guid]::NewGuid().ToString('N'))
    $d = Join-Path $root 'crossing-rates'; New-Item -ItemType Directory -Path $d | Out-Null
    $held = & $During $d
    $errFile = Join-Path $root 'stderr.txt'
    $t = $(if ($TempOverride) { $TempOverride } else { $root })
    $old = $env:TEMP; $env:TEMP = $t; $env:TMP = $t
    try { $out = @(& pwsh -NoProfile -File $Script @ScriptArgs 2>$errFile); $exit = $LASTEXITCODE }
    finally { $env:TEMP = $old; $env:TMP = $old; if ($held) { $held.Dispose() } }
    [pscustomobject]@{ Last = $(if ($out.Count) { "$($out[-1])" } else { '<no stdout>' }); Err = (Get-Content -LiteralPath $errFile -Raw); Exit = $exit }
}

# 34. Refused by the lock: last stdout line names the refusal and exit 3.
$r = Invoke-ScriptStdout @('-Tag', 't', '-Seconds', '10', '-CheckOnly', '-XperfPath', 'C:\no-such-xperf.exe') { param($d) [IO.File]::Open((Join-Path $d 'trace-admin.lock'), 'OpenOrCreate', 'ReadWrite', 'None') }
Check '34. refused by the lock: last stdout line, exit 3' ($r.Exit -eq 3 -and $r.Last -eq 'trace-admin ended: exit 3 (refused)' -and $r.Err -match 'another trace-admin run') "$($r.Exit): last '$($r.Last)'; err $($r.Err)"

# 35. Refused by a later check: the same last line.
$r = Invoke-ScriptStdout @('-Tag', 't', '-Seconds', '10', '-CheckOnly', '-XperfPath', 'C:\no-such-xperf.exe')
Check '35. refused by check 2: last stdout line, exit 3' ($r.Exit -eq 3 -and $r.Last -eq 'trace-admin ended: exit 3 (refused)' -and $r.Err -match 'xperf.exe not found') "$($r.Exit): last '$($r.Last)'; err $($r.Err)"

# 36. An unexpected error (here TEMP on a drive letter that does not exist,
# so creating the trace folder fails before any check; first written with a
# missing -TestSessionList, which depended on the real logman answering and
# failed once when it returned 0x80071068): its message on stderr, then the
# last line with exit 1.
$free = [char[]](90..68) | Where-Object { -not (Test-Path "$($_):\") } | Select-Object -First 1
$r = Invoke-ScriptStdout @('-Tag', 't', '-Seconds', '10', '-CheckOnly') -TempOverride "$($free):
o-such-temp"
Check '36. unexpected error: message on stderr, last stdout line, exit 1' ($r.Exit -eq 1 -and $r.Last -eq 'trace-admin ended: exit 1 (error)' -and $r.Err -match 'ERROR: ') "$($r.Exit): last '$($r.Last)'; err $($r.Err)"

# --- 2026-12-08, test-6: with -MaxFileMB 50 the kernel part went from below
# the 95 % bound to ETW's cap between two once-a-second checks, and ETW ended
# the kernel session (54 lost buffers). The size bound is now the cap minus
# max(5 %, 768 MB), the kernel session's 512 MB of buffers plus 256 MB,
# checked every 250 ms; a cap below 1,024 MB (a bound under 256 MB) is
# refused.

# 37. The bound for three caps.
Check '37. size bound: 1024 MB cap -> 256 MB' ((Get-SizeBoundBytes 1024) -eq 256MB) "$(Get-SizeBoundBytes 1024)"
Check '37. size bound: 2048 MB cap -> 1280 MB' ((Get-SizeBoundBytes 2048) -eq 1280MB) "$(Get-SizeBoundBytes 2048)"
Check '37. size bound: 8192 MB cap -> 7424 MB' ((Get-SizeBoundBytes 8192) -eq 7424MB) "$(Get-SizeBoundBytes 8192)"

# 38. A cap below the minimum is refused with the minimum named; the
# minimum itself is accepted.
$why = Get-CapRefusal 1023
Check '38. cap 1023 MB: refused, minimum named' ($null -ne $why -and $why -match 'minimum cap is 1024 MB') "$why"
Check '38. cap 1024 MB: accepted' ($null -eq (Get-CapRefusal 1024)) "$(Get-CapRefusal 1024)"

# 39. The whole script refuses -MaxFileMB 50 before the lock and any other
# check, with the plain message and the last line.
$r = Invoke-ScriptStdout @('-Tag', 't', '-Seconds', '10', '-MaxFileMB', '50', '-CheckOnly', '-XperfPath', 'C:\no-such-xperf.exe')
Check '39. -MaxFileMB 50: refused with the minimum, exit 3' ($r.Exit -eq 3 -and $r.Err -match 'minimum cap is 1024 MB' -and $r.Err -notmatch 'xperf.exe not found' -and $r.Last -eq 'trace-admin ended: exit 3 (refused)') "$($r.Exit): last '$($r.Last)'; err $($r.Err)"

# 40. A part already past the bound is seen within one 250 ms check, not
# after a whole second.
Reset; Parts
$k = Sess 'NT Kernel Logger' $kpart (Starter 'NT Kernel Logger' $kpart) (Stopper 'NT Kernel Logger') $false
$g = Sess 'crossings-gpu' $gpart (Starter 'crossings-gpu' $gpart) (Stopper 'crossings-gpu') $false
$sw = [Diagnostics.Stopwatch]::StartNew()
$c = Invoke-Capture @($k, $g) $ready @('tag=t') 30 1 @() 6>$null 3>$null
$ms = $sw.ElapsedMilliseconds
Check '40. part past the bound: size stop within 250 ms checks' ("$($c.StopReason)" -like 'size*' -and $ms -lt 900) "$($c.StopReason) after $ms ms"

# --- 2026-12-08, test-8: after a real Ctrl+C during tracing the run wrote
# "without an outcome" but pwsh exited with 0, so an interrupted run read as
# a success to anything checking only the exit code. An interrupted run must
# end with exit 5.
#
# 41. A real Ctrl+C: the script runs in a child pwsh with its own (hidden)
# console, stdout and stderr to files, TEMP pointed at a new folder, and
# -TestWaitSeconds 30. Once its stdout shows "test wait", a second pwsh
# detaches from this console, attaches to the child's and sends CTRL_C_EVENT
# to it (it ignores the event itself). Expected: the child ends well before
# 30 s, its last stdout line names the interruption and exit 5.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ConsoleChild {
    [StructLayout(LayoutKind.Sequential)] struct SA { public int n; public IntPtr sd; public bool inherit; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct SI {
        public int cb; public string reserved, desktop, title;
        public int x, y, xs, ys, xc, yc, fill, flags; public short show, r2; public IntPtr r3, hin, hout, herr; }
    [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr hp, ht; public int pid, tid; }
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr CreateFileW(string n, uint a, uint s, ref SA sa, uint c, uint f, IntPtr t);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool CreateProcessW(string app, System.Text.StringBuilder cmd, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string dir, ref SI si, out PI pi);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
    [DllImport("kernel32")] static extern bool GetExitCodeProcess(IntPtr h, out int code);
    // Starts cmdLine in a new hidden console with stdout and stderr to files;
    // returns the process handle (kept open for the exit code) and the id.
    public static IntPtr Start(string cmdLine, string outPath, string errPath, string dir, out int pid) {
        var sa = new SA { n = Marshal.SizeOf(typeof(SA)), inherit = true };
        IntPtr ho = CreateFileW(outPath, 0x40000000, 3, ref sa, 2, 0x80, IntPtr.Zero);
        IntPtr he = CreateFileW(errPath, 0x40000000, 3, ref sa, 2, 0x80, IntPtr.Zero);
        var si = new SI { cb = Marshal.SizeOf(typeof(SI)), flags = 0x101, show = 0, hout = ho, herr = he };
        PI pi;
        bool ok = CreateProcessW(null, new System.Text.StringBuilder(cmdLine), IntPtr.Zero, IntPtr.Zero, true, 0x10, IntPtr.Zero, dir, ref si, out pi);
        int err = Marshal.GetLastWin32Error();
        CloseHandle(ho); CloseHandle(he);
        if (!ok) throw new System.ComponentModel.Win32Exception(err);
        CloseHandle(pi.ht); pid = pi.pid; return pi.hp;
    }
    // Waits up to ms; returns the exit code, or null if still running.
    public static int? Wait(IntPtr hp, uint ms) {
        if (WaitForSingleObject(hp, ms) != 0) return null;
        int code; GetExitCodeProcess(hp, out code); return code;
    }
    public static void Close(IntPtr hp) { CloseHandle(hp); }
}
'@
$senderScript = Join-Path $tmp 'send-ctrl-c.ps1'
Set-Content -LiteralPath $senderScript -Value @'
param([int] $Target)
Add-Type -Namespace W -Name K -MemberDefinition @"
[DllImport("kernel32")] public static extern bool FreeConsole();
[DllImport("kernel32")] public static extern bool AttachConsole(int pid);
[DllImport("kernel32")] public static extern bool SetConsoleCtrlHandler(System.IntPtr h, bool add);
[DllImport("kernel32")] public static extern bool GenerateConsoleCtrlEvent(int ev, int group);
"@
$null = [W.K]::FreeConsole()
$a = [W.K]::AttachConsole($Target)
$h = [W.K]::SetConsoleCtrlHandler([System.IntPtr]::Zero, $true)
$g = [W.K]::GenerateConsoleCtrlEvent(0, 0)
Start-Sleep -Milliseconds 500
if ($a -and $h -and $g) { exit 0 } else { exit 1 }
'@
$root = Join-Path $tmp ("run-" + [guid]::NewGuid().ToString('N')); New-Item -ItemType Directory -Path (Join-Path $root 'crossing-rates') | Out-Null
$outF = Join-Path $root 'stdout.txt'; $errF = Join-Path $root 'stderr.txt'
$pwshExe = (Get-Command pwsh).Source
$cmdLine = "`"$pwshExe`" -NoProfile -File `"$Script`" -Tag t -Seconds 10 -CheckOnly -TestWaitSeconds 30 -XperfPath C:\no-such-xperf.exe"
$old = $env:TEMP; $env:TEMP = $root; $env:TMP = $root
try { $childPid = 0; $hp = [ConsoleChild]::Start($cmdLine, $outF, $errF, $PSScriptRoot, [ref] $childPid) }
finally { $env:TEMP = $old; $env:TMP = $old }
$sw = [Diagnostics.Stopwatch]::StartNew(); $waiting = $false
while ($sw.Elapsed.TotalSeconds -lt 20 -and -not $waiting) {
    Start-Sleep -Milliseconds 200
    $waiting = (Test-Path $outF) -and ((Get-Content -LiteralPath $outF -Raw) -match 'test wait')
}
$sent = $null
if ($waiting) { & pwsh -NoProfile -File $senderScript -Target $childPid; $sent = $LASTEXITCODE }
$code = [ConsoleChild]::Wait($hp, 25000)
if ($null -eq $code) { Stop-Process -Id $childPid -Force; $null = [ConsoleChild]::Wait($hp, 5000) }
[ConsoleChild]::Close($hp)
$lines = @(Get-Content -LiteralPath $outF | Where-Object { $_ -ne '' })
$last = $(if ($lines.Count) { $lines[-1] } else { '<no stdout>' })
$elapsed = $sw.Elapsed.TotalSeconds
Check '41. harness: child reached the wait and Ctrl+C was sent' ($waiting -and $sent -eq 0) "waiting $waiting, sender exit $sent"
Check '41. real Ctrl+C: interrupted before the wait ended' ($null -ne $code -and $elapsed -lt 28) ("exit {0}, {1:N1} s" -f $code, $elapsed)
Check '41. real Ctrl+C: last line names the interruption, exit 5' ($code -eq 5 -and $last -eq 'trace-admin ended: exit 5 (interrupted, for example by Ctrl+C)') "exit $code; last '$last'; stderr $(Get-Content -LiteralPath $errF -Raw)"

# --- An interrupted run ends its process with [Environment]::Exit(5), which
# would close an interactive shell that ran the script with & or dot-
# sourcing; only a start as its own process with pwsh -File is accepted.
#
# 42. Test-FileStart on command lines.
$sp = Join-Path $PSScriptRoot 'trace-admin.ps1'
Check '42. -File with a relative path from its folder: accepted' (Test-FileStart @('pwsh.dll', '-NoProfile', '-File', 'trace-admin.ps1', '-Tag', 'x') $sp $PSScriptRoot)
Check '42. -f abbreviation with a full path, other case: accepted' (Test-FileStart @('pwsh.dll', '-f', $sp.ToUpperInvariant()) $sp 'C:\')
Check '42. interactive shell (no -File): refused' (-not (Test-FileStart @('pwsh.dll', '-NoProfile') $sp $PSScriptRoot))
Check '42. -Command "& .\trace-admin.ps1": refused' (-not (Test-FileStart @('pwsh.dll', '-Command', '& .\trace-admin.ps1 -Tag x') $sp $PSScriptRoot))
Check '42. -File naming another script: refused' (-not (Test-FileStart @('pwsh.dll', '-File', 'other.ps1') $sp $PSScriptRoot))
Check '42. -File as the last argument, no path: refused' (-not (Test-FileStart @('pwsh.dll', '-File') $sp $PSScriptRoot))

# 43. The whole script, run with & inside pwsh -Command: refused before
# anything else (here before the cap and xperf checks), with the plain
# message and the last line.
$errFile = Join-Path $tmp 'stderr-43.txt'
# pwsh -Command reports 1 when its last command failed, not the script's
# exit code; the script's code is $LASTEXITCODE inside that shell, passed
# out explicitly (first written without this, the run showed exit 1).
$out = @(& pwsh -NoProfile -Command "& '$Script' -Tag t -Seconds 10 -MaxFileMB 50 -CheckOnly -XperfPath C:\no-such-xperf.exe; exit `$LASTEXITCODE" 2>$errFile); $exit = $LASTEXITCODE
$err = Get-Content -LiteralPath $errFile -Raw
$last = $(if ($out.Count) { "$($out[-1])" } else { '<no stdout>' })
Check '43. started with & inside a shell: refused first, exit 3' ($exit -eq 3 -and $err -match 'pwsh -NoProfile -File' -and $err -notmatch 'minimum cap|xperf.exe not found' -and $last -eq 'trace-admin ended: exit 3 (refused)') "exit $exit; last '$last'; err $err"

Remove-Item -LiteralPath $tmp -Recurse -Force
Remove-Item function:global:logman
if ($failed) { "$failed case(s) failed"; exit 1 } else { 'all cases passed'; exit 0 }
