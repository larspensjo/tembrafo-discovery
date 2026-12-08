# sample-counters.tests.ps1 - tests sample-counters.ps1 -WaitForTag without
# administrator rights and without a trace. Each case runs the real sampler as
# a child process with TEMP pointed at a new, empty folder; this script plays
# trace-admin.ps1's part by writing <tag>.ready and holding the part files
# open. The stand-in workload is "cmd /c exit 0". Run:
#   pwsh -NoProfile -File sample-counters.tests.ps1 [-Sampler <path>]
# Exit code 0 when every case passes. The folders are deleted at the end.
param([string] $Sampler = "$PSScriptRoot\sample-counters.ps1")
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$failed = 0
function Check([string] $name, [bool] $ok, [string] $detail = '') {
    if ($ok) { "pass  $name" } else { "FAIL  $name  $detail"; $script:failed++ }
}

# Runs one case. $Script is a scriptblock run in this process while the
# sampler runs; it gets the case's crossing-rates folder and the stopwatch.
# Returns the sampler's output, its CSV meta lines and whether it started the
# workload.
function Invoke-Case([int] $Timeout, [int] $Pre, [scriptblock] $Script, [scriptblock] $Before = {}, [int] $Interval = 1000, [string] $Work = '"/c exit 0"') {
    $root = Join-Path $env:TEMP ("sc-tests-" + [guid]::NewGuid().ToString('N'))
    $dir = Join-Path $root 'crossing-rates'
    New-Item -ItemType Directory -Path $dir | Out-Null
    & $Before $dir
    $so = Join-Path $root 'out.txt'; $se = Join-Path $root 'err.txt'
    $old = $env:TEMP; $env:TEMP = $root; $env:TMP = $root
    try {
        $p = Start-Process pwsh -PassThru -NoNewWindow -RedirectStandardOutput $so -RedirectStandardError $se -ArgumentList @(
            '-NoProfile', '-File', $Sampler, '-Tag', 'tcase', '-PreSeconds', $Pre, '-PostSeconds', '0',
            '-WaitForTag', 'tcase', '-WaitTimeoutSeconds', $Timeout, '-IntervalMs', $Interval, '-WorkloadExe', 'cmd.exe', '-WorkloadArgs', $Work, '-WorkDir', "`"$root`"")
    } finally { $env:TEMP = $old; $env:TMP = $old }
    $held = [System.Collections.Generic.List[IDisposable]]::new()
    try {
        & $Script $dir $held
        $p.WaitForExit(90000) | Out-Null
    } finally { foreach ($h in $held) { $h.Dispose() } }
    $text = (Get-Content $so, $se -Raw -ErrorAction SilentlyContinue) -join "`n"
    $csv = @(Get-ChildItem -LiteralPath $dir -Filter 'tcase-*.csv')
    $meta = if ($csv.Count) { @(Get-Content -LiteralPath $csv[0].FullName | Where-Object { $_ -like 'M,*' }) } else { @() }
    Remove-Item -LiteralPath $root -Recurse -Force
    [pscustomobject]@{ Text = $text; Meta = ($meta -join ' | '); Started = [bool]($meta -match ',workload_pid,'); Exit = $p.ExitCode }
}
# Makes the trace ready: both part files held open (as ETW holds them) and
# the ready file written now.
function Set-Ready([string] $dir, $held, [switch] $NoHold) {
    $k = Join-Path $dir 'tcase.kernel.etl'; $g = Join-Path $dir 'tcase.gpu.etl'
    if ($NoHold) { Set-Content $k 'k'; Set-Content $g 'g' }
    else {
        $held.Add([IO.File]::Open($k, 'OpenOrCreate', 'ReadWrite', 'None'))
        $held.Add([IO.File]::Open($g, 'OpenOrCreate', 'ReadWrite', 'None'))
    }
    Set-Content -LiteralPath (Join-Path $dir 'tcase.ready') -Value ('tag=tcase', "kernel=$k", "gpu=$g", 'ready=now')
}

# 1. A ready file left over before the sampler starts: refused, nothing started.
$r = Invoke-Case 10 1 {} { param($d) Set-Content (Join-Path $d 'tcase.ready') 'tag=tcase' }
Check 'leftover ready file: refused, not started' ((-not $r.Started) -and $r.Text -match 'leftover') "$($r.Text)"

# 2. Never ready: times out, nothing started.
$r = Invoke-Case 3 1 {}
Check 'never ready: timeout, not started' ((-not $r.Started) -and $r.Meta -match 'wait_timeout') "$($r.Meta)"

# 3. Ready after about 2 s: started.
$r = Invoke-Case 20 1 { param($d, $h) Start-Sleep -Seconds 2; Set-Ready $d $h; Start-Sleep -Seconds 6 }
Check 'ready after 2 s: started' ($r.Started -and $r.Meta -match 'ready_seen') "$($r.Meta) $($r.Text)"

# 4. A ready file whose part files are not held open (a dead trace): not
# accepted, times out.
$r = Invoke-Case 4 1 { param($d, $h) Start-Sleep -Seconds 1; Set-Ready $d $h -NoHold }
Check 'part files not held: not started' ((-not $r.Started) -and $r.Text -match 'not-held') "$($r.Text)"

# 5. A ready file dated before the sampler started (a stale record): not
# accepted, times out.
$r = Invoke-Case 4 1 { param($d, $h) Start-Sleep -Seconds 1; Set-Ready $d $h; (Get-Item (Join-Path $d 'tcase.ready')).LastWriteTimeUtc = [DateTime]::UtcNow.AddHours(-1) }
Check 'stale ready file: not started' ((-not $r.Started) -and $r.Text -match 'stale') "$($r.Text)"

# 6. Ready, then the trace ends during the 4 s pre-roll: refused, not started.
$r = Invoke-Case 20 4 { param($d, $h) Start-Sleep -Seconds 1; Set-Ready $d $h; Start-Sleep -Seconds 2; Remove-Item (Join-Path $d 'tcase.ready'); foreach ($x in $h) { $x.Dispose() }; $h.Clear() }
Check 'trace ends during pre-roll: not started' ((-not $r.Started) -and $r.Meta -match 'ready_lost') "$($r.Meta)"

# 7. The trace becomes ready before a poll that returns after the deadline:
# with 4 s between samples and a 3 s timeout, the second poll comes at about
# 4 s. The file is written about 1.5 s after the sampler's CSV appears, so
# between the two polls. That poll must time out, not start the workload.
$r = Invoke-Case 3 0 -Interval 4000 -Script { param($d, $h)
    $t = [Diagnostics.Stopwatch]::StartNew()
    while (-not (Get-ChildItem -LiteralPath $d -Filter 'tcase-*.csv') -and $t.Elapsed.TotalSeconds -lt 20) { Start-Sleep -Milliseconds 50 }
    Start-Sleep -Milliseconds 1500; Set-Ready $d $h; Start-Sleep -Seconds 5 }
Check 'ready after the deadline: not started' ((-not $r.Started) -and $r.Meta -match 'wait_timeout') "$($r.Meta)"

# 8. A ready file for another tag: ignored, times out.
$r = Invoke-Case 3 0 { param($d, $h) Start-Sleep -Seconds 1; Set-Content (Join-Path $d 'other.ready') 'tag=other' }
Check 'other tag: not started' (-not $r.Started) "$($r.Meta)"

# --- Third review, 2026-12-08.

# 9. Finding 7: a ready file whose part-file fields name directories (which
# an exclusive open also refuses): not ready, not started.
$r = Invoke-Case 4 0 { param($d, $h)
    Start-Sleep -Seconds 1
    $k = Join-Path $d 'dir-k'; $g = Join-Path $d 'dir-g'; New-Item -ItemType Directory $k, $g | Out-Null
    Set-Content -LiteralPath (Join-Path $d 'tcase.ready') -Value ('tag=tcase', "kernel=$k", "gpu=$g", 'ready=now') }
Check '9. part-file fields name directories: not started' (-not $r.Started) "$($r.Meta) $($r.Text)"

# 10. Finding 7: the fields name held files that are not the tag's part
# files: not ready, not started.
$r = Invoke-Case 4 0 { param($d, $h)
    Start-Sleep -Seconds 1
    $k = Join-Path $d 'other.kernel.etl'; $g = Join-Path $d 'other.gpu.etl'
    $h.Add([IO.File]::Open($k, 'OpenOrCreate', 'ReadWrite', 'None')); $h.Add([IO.File]::Open($g, 'OpenOrCreate', 'ReadWrite', 'None'))
    Set-Content -LiteralPath (Join-Path $d 'tcase.ready') -Value ('tag=tcase', "kernel=$k", "gpu=$g", 'ready=now') }
Check "10. fields name another tag's held files: not started" (-not $r.Started) "$($r.Meta) $($r.Text)"

# 11. Finding 8: the workload exits, then the trace stops, both between two
# samples. The order is not known to the sampler: recorded as unknown, not
# as a trace that ended under the workload.
$r = Invoke-Case 20 0 { param($d, $h)
    Start-Sleep -Seconds 1; Set-Ready $d $h
    $t = [Diagnostics.Stopwatch]::StartNew()
    while (-not (Get-ChildItem -LiteralPath $d -Filter 'tcase-*.stdout.txt') -and $t.Elapsed.TotalSeconds -lt 20) { Start-Sleep -Milliseconds 20 }
    Start-Sleep -Milliseconds 300
    Remove-Item (Join-Path $d 'tcase.ready'); foreach ($x in $h) { $x.Dispose() }; $h.Clear(); Start-Sleep -Seconds 3 }
Check '11. workload exit and trace stop between samples: order unknown' ($r.Started -and $r.Meta -notmatch ',ready_gone,' -and $r.Meta -match ',ready_gone_order_unknown,') "$($r.Meta)"

# 12. Finding 8, the other side: the trace stops while the workload still
# runs (about 4 s): a definite ready_gone.
$r = Invoke-Case 20 0 -Work '"/c ping -n 5 127.0.0.1 >nul"' -Script { param($d, $h)
    Start-Sleep -Seconds 1; Set-Ready $d $h
    $t = [Diagnostics.Stopwatch]::StartNew()
    while (-not (Get-ChildItem -LiteralPath $d -Filter 'tcase-*.stdout.txt') -and $t.Elapsed.TotalSeconds -lt 20) { Start-Sleep -Milliseconds 20 }
    Start-Sleep -Milliseconds 1200
    Remove-Item (Join-Path $d 'tcase.ready'); foreach ($x in $h) { $x.Dispose() }; $h.Clear(); Start-Sleep -Seconds 6 }
Check '12. trace stops under a running workload: ready_gone' ($r.Started -and $r.Meta -match ',ready_gone,' -and $r.Meta -notmatch 'order_unknown') "$($r.Meta)"

# 13. Finding 7, the open's failure itself, on Test-Held loaded alone: only
# a sharing violation means held. A file whose read is denied by its ACL
# also refuses an exclusive open, but is not evidence of a writer.
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Sampler, [ref]$null, [ref]$null)
foreach ($f in $ast.FindAll({ $args[0] -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $args[0].Name -eq 'Test-Held' }, $false)) { Invoke-Expression $f.Extent.Text }
$root = Join-Path $env:TEMP ("sc-held-" + [guid]::NewGuid().ToString('N')); New-Item -ItemType Directory $root | Out-Null
$free = Join-Path $root 'free.etl'; $heldF = Join-Path $root 'held.etl'; $denied = Join-Path $root 'denied.etl'
Set-Content $free 'f'; Set-Content $denied 'd'
$h = [IO.File]::Open($heldF, 'OpenOrCreate', 'ReadWrite', 'None')
$me = [Security.Principal.WindowsIdentity]::GetCurrent().User
$rule = [Security.AccessControl.FileSystemAccessRule]::new($me, 'Read', 'Deny')
$acl = Get-Acl -LiteralPath $denied; $acl.AddAccessRule($rule); Set-Acl -LiteralPath $denied $acl
try {
    Check '13. held file: held' (Test-Held $heldF)
    Check '13. free file: not held' (-not (Test-Held $free))
    Check '13. access denied: not held' (-not (Test-Held $denied))
    Check '13. missing file: not held' (-not (Test-Held (Join-Path $root 'gone.etl')))
} finally {
    $h.Dispose()
    $acl = Get-Acl -LiteralPath $denied; [void]$acl.RemoveAccessRule($rule); Set-Acl -LiteralPath $denied $acl
    Remove-Item -LiteralPath $root -Recurse -Force
}

if ($failed) { "$failed case(s) failed"; exit 1 } else { 'all cases passed'; exit 0 }
