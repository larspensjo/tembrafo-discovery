# Tests of the README's trace commands (section "Command"): the guarded
# delete must remove the trace and its dump only when tracestats, the dump
# and the analysis all succeeded, where the dump's 262403 (xperf's return
# after "invalid data events have been encountered", seen on every trace
# of 2026-12-08 and 2026-12-09) counts as success and no other non-zero
# code does. The lines are taken from README.md itself, with xperf and
# crossings.exe replaced by stubs that return chosen exit codes. Nothing
# is traced; run with: pwsh -NoProfile -File readme-commands.tests.ps1
# A dump that returned 262403 is deleted only after the operator has set
# $dumpChecked = $true by hand (review 2026-12-09, P1); the stub paths are
# bound to variables so a temporary folder with spaces works (P3).
$ErrorActionPreference = 'Stop'
$readme = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'README.md')
$i0 = [array]::FindIndex($readme, [Predicate[string]] { param($l) $l -like '$x = *xperf.exe*' })
$i1 = [array]::FindIndex($readme, [Predicate[string]] { param($l) $l -like '& $B\crossings.exe etw*' })
$del = $readme | Where-Object { $_ -like 'if ($traceOk*' } | Select-Object -First 1
if ($i0 -lt 0 -or $i1 -lt 0 -or -not $del) { throw 'README trace lines not found' }
$lines = $readme[$i0..($i1 + 1)] + $del

$dir = Join-Path ([IO.Path]::GetTempPath()) ("readme-cmd-test-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $dir | Out-Null
# PowerShell stubs, not .cmd: cmd.exe mangles a quoted .cmd path that is
# followed by quoted arguments when the path has spaces; xperf and
# crossings are .exe files, which do not have that problem.
Set-Content (Join-Path $dir 'xperf.ps1') 'if ($args[3] -eq ''tracestats'') { exit [int]$env:TS_CODE }; exit [int]$env:DUMP_CODE' -Encoding ascii
Set-Content (Join-Path $dir 'crossings.ps1') 'exit [int]$env:AN_CODE' -Encoding ascii
$env:STUB_DIR = $dir
$prelude = '$stubXperf = Join-Path $env:STUB_DIR ''xperf.ps1''; $stubAn = Join-Path $env:STUB_DIR ''crossings.ps1''; $stubRun = Join-Path $env:STUB_DIR ''run'''
$body = $lines[0..($lines.Count - 2)] | ForEach-Object {
    if ($_ -like '$x = *') { '$x = $stubXperf' }
    elseif ($_ -like '$t = *') { '$t = $stubRun' }
    else { $_ -replace '\$B\\crossings\.exe', '$stubAn' }
}
$codeUnchecked = (@($prelude) + $body + $del) -join "`n"
$codeChecked = (@($prelude) + $body + '$dumpChecked = $true' + $del) -join "`n"

$fails = 0
function Test-Case([string] $name, [int] $ts, [int] $dump, [int] $an, [bool] $wantDeleted, [bool] $checked = $false) {
    $code = if ($checked) { $codeChecked } else { $codeUnchecked }
    Set-Content "$dir\run.etl" 'e'; Set-Content "$dir\run.csv" 'c'
    $env:TS_CODE = $ts; $env:DUMP_CODE = $dump; $env:AN_CODE = $an
    $null = & ([scriptblock]::Create($code)) 2>&1
    $gone = -not (Test-Path "$dir\run.etl") -and -not (Test-Path "$dir\run.csv")
    $kept = (Test-Path "$dir\run.etl") -and (Test-Path "$dir\run.csv")
    $ok = if ($wantDeleted) { $gone } else { $kept }
    "{0}: {1} (tracestats {2}, dump {3}, analysis {4}, check recorded {6}; want {5})" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $name, $ts, $dump, $an, ($(if ($wantDeleted) { 'deleted' } else { 'kept' })), $checked
    if (-not $ok) { $script:fails++ }
}
try {
    Test-Case 'all succeed' 0 0 0 $true
    Test-Case 'dump warns 262403, no completeness check recorded' 0 262403 0 $false
    Test-Case 'dump warns 262403, completeness check recorded' 0 262403 0 $true $true
    Test-Case 'dump fails 1, check recorded anyway' 0 1 0 $false $true
    Test-Case 'analysis fails after a warning, check recorded' 0 262403 1 $false $true
    Test-Case 'dump fails 1' 0 1 0 $false
    Test-Case 'dump returns a neighbouring code 262402' 0 262402 0 $false
    Test-Case 'dump returns 262404' 0 262404 0 $false
    Test-Case 'tracestats fails' 1 0 0 $false
    Test-Case 'tracestats returns 262403 (accepted only for the dump)' 262403 0 0 $false
    Test-Case 'analysis fails' 0 0 1 $false
    Test-Case 'analysis returns 262403' 0 262403 262403 $false
} finally { Remove-Item -Recurse -Force $dir; Remove-Item Env:TS_CODE, Env:DUMP_CODE, Env:AN_CODE, Env:STUB_DIR -ErrorAction SilentlyContinue }
"$fails failed"
exit [int]($fails -gt 0)
