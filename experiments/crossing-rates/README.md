# Crossing rates of the selected applications (R05, R06)

How often do a game, a complete build and the idle machine cross into the
kernel, and into what would be another application or service on
Tembrafo, per second, per frame and per compiled crate? At the bare-metal
costs the [boundary probe](../boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)
measured (policy A with the TSA microcode: 189 ns per system call, 985 ns
per round trip into another address space), what share of the run time
would those crossings take, and does the wall-less path's saving exceed
the 1 % yardstick for either workload?

The owner confirmed this step on 2026-12-07 and named the workloads: the
Meridian game (the OML engine with the spaceship bundle) and a compiler
run or complete build
([answer](../../research/security/application.md#open-owner-questions),
[next step](../../handoff.md#next-step)). Rates on Windows only
approximate what the applications would do on Tembrafo's interface.

## Hardware and software

The workstation of the [lab inventory](../../environment.md): Ryzen 7
5800X3D (16 logical processors), RTX 3070 Ti (driver 32.0.16.2147),
Windows 11 Home build 26300 under Hyper-V with virtualization-based
security, sv-SE locale. Windows Performance Toolkit 10.0.26100 (`xperf`,
`wpa`) was already installed; `typeperf`, `logman`, `tracerpt` and `wpr`
ship with Windows. rustc 1.99.1.

## Method

Two levels, so that the cheap one can run without administrator rights
and the expensive one only in short, bounded windows.

**Counters, no administrator rights**
([`sample-counters.ps1`](sample-counters.ps1)). About once a second the
script reads the System, Process, Thread, GPU Engine and Memory counter
categories as raw cumulative values, through
`PerformanceCounterCategory.ReadCategory`, and appends them to a CSV file
under `%TEMP%\crossing-rates\`. It can start one workload and mark when it
started and ended. Each process row carries the process's creation time
(the "elapsed time" counter's raw value, a UTC FILETIME equal to
`Process.StartTime`), each snapshot the wall clock, and the workload's
own start time is recorded; files written before 2026-12-08 lack these
fields. Since the third review of 2026-12-08 each thread row also
carries the thread's creation time, each GPU row its engine's identity
(`luid_…_phys_N_eng_N`), and the file names the .NET type of the system
call and context-switch counters (`RateOfCountsPerSecond32` on this
machine: a 32-bit raw value that wraps).
**Waiting for a trace, `-WaitForTag TAG`** (since the review of
2026-12-08; it replaced `-WaitForSession`, which polled `logman` for the
GPU session). `trace-admin.ps1 -Tag TAG` writes
`%TEMP%\crossing-rates\TAG.ready` once it has confirmed both its sessions
writing this run's part files, and deletes it before it stops them. The
sampler starts the workload only if that file exists, was written after
the sampler started, names exactly this tag's two part files, and both
are regular files held open by their writer, shown by an exclusive open
refused with a sharing violation (since the third review: before it,
any paths were accepted and any refusal counted, so a ready file naming
two directories passed); it checks this at every sample of the wait and the pre-roll and
once more right before the launch, and checks the deadline after each
check. A ready file present at its start refuses, a trace that stops
being ready in the pre-roll refuses, and a trace that ends while the
workload runs is recorded as `ready_gone`, but only if the workload is
still running when the sampler sees the trace gone; if both ended between
two samples, which ended first is unknown, and the sampler records
`ready_gone_order_unknown` (third review: before it, that case was
recorded as `ready_gone` and the analysis refused a run that may have
been fully traced). No refusal starts the
workload. Every run of the sampler also refuses if a trace part file
(`*.kernel.etl`, `*.gpu.etl`) in `%TEMP%\crossing-rates` cannot be opened
exclusively: without administrator rights that is the only sign of a
running kernel session (see below).
[`sample-counters.tests.ps1`](sample-counters.tests.ps1) runs the real
sampler twelve times with `TEMP` redirected and this script playing the
trace's part (a leftover ready file, never ready, ready after 2 s, part
files not held, a stale ready file, a trace that ends in the pre-roll,
ready only after the deadline, another tag; since the third review, a
ready file naming directories, one naming another tag's held files, a
workload and trace both ending between samples, and a trace ending under
a running workload), and tests the held check alone on a held, a free,
a missing and an access-denied file (only the held one counts); all
pass. Three mutants of the third review's fixes (any open failure counts
as held, any named files accepted, every trace end recorded as
`ready_gone`) each fail their case. Of five mutants,
four fail their case; the fifth, without the per-sample pre-roll check,
passes because the check at launch catches the same case, and removing
both fails.
[`crossings.rs`](crossings.rs) then finds the measured process tree and
sums, per process and per thread, the increase of each count over the
window. A process is its pid and creation time, since Windows reuses
pids; its creator is the process holding the creator pid that was created
last at or before it. Files without creation times fall back to the
rule of 2026-12-07 (see "A correction found in these runs" below) and the
report says so. A window whose workload failed or did not end, whose
sampler did not finish, or whose trace ended under the workload is
refused unless `--allow-flagged` is given, and then each reason is
printed as `FLAGGED`; a file without a window end (the sampler stopped
at `-MaxWorkloadSeconds`) then ends at its last complete snapshot, and
says so. `ready_gone_order_unknown` is printed as a `NOTE`, not refused.
Since the third review of 2026-12-08: machine and thread counts are
summed over adjacent samples, modulo 2^32 for a 32-bit counter (a
rollover had zeroed a window); a thread is its process instance, thread
id and creation time, and in older files a thread that disappears for a
sample or whose count drops starts a new lifetime (a reused thread id
had cancelled a thread's count); and each GPU engine is differenced on
its own before the sum by engine type (summing first had hidden the
increase of an engine that disappeared). Older files without the counter
type, thread creation time or engine identity print the width assumed
and that the GPU figure is ambiguous.

| Per process tree | Whole machine only |
| --- | --- |
| CPU time, page faults, I/O read, write and other operations (files, network and devices together), context switches (summed over the tree's threads), GPU engine running time per engine type | System calls, context switches, available memory |

Three choices were measured before the pilot (2026-12-07):

- `Get-Counter` and `typeperf` with `Process(*)` expand the instance
  list once and never see a process started later; a fresh `Get-Counter`
  call does, but reading every thread that way took about 26 s and 38 s
  of CPU per sample. `ReadCategory` reads all four categories, with about
  6,150 threads, in 0.07–0.11 s of CPU once warm.
- The counter names are localized: the category is "Tråd", and the keys
  come back in English for System and Process and in Swedish for Tråd.
  The script accepts both.
- The physical-disk category ("Fysisk disk") returned no instances
  through `ReadCategory`, so disk transfers are left to the kernel trace.

**Kernel trace, run by the owner in an administrator shell**
([`trace-admin.ps1`](trace-admin.ps1); the orchestration session reads it
first). Its header states what it starts (the NT Kernel Logger and one
DxgKrnl session), what it leaves behind (one `.etl` file under
`%TEMP%\crossing-rates\`), its bounds (a `-Seconds` target on a monotonic
clock, checked every 250 ms; ETW's `-MaxFile` per session, at least
1,024 MB, and a stop at the cap minus max(5 %, 768 MB)), its requested buffer memory (up to 640 MB non-paged, which
ETW may adjust), its checks in order, and the assumptions they rely on.
Since the third review of 2026-12-08, a run lock
(`trace-admin.lock`, opened exclusively before any check, held until
the merge is done and deleted by Windows when the handle closes) refuses
a second invocation of any tag: two runs with the same tag could both
pass the checks, and the loser's cleanup then saw the winner's session
writing the same part file, stopped it and deleted its ready file. A
session confirmed at the start but gone before the stop ended early, so
its part file does not cover the run: nothing is merged. Check 4 now
budgets four times `-MaxFileMB` (two full parts and a merged copy as
large as both), and the free space is checked again against the parts'
actual size right before the merge.
Since the two reviews of 2026-12-08, each session is marked attempted
before its start runs, and confirmed only if the start returned 0 and
`logman`'s `Output Location` field is, as a whole normalized path, this
run's part file (a longer name that starts the same, the path in another
field, two such fields or a missing one do not count). In a `finally`
block every attempted session is resolved on its own: not listed means
nothing to stop; shown writing this run's file at that moment (checked
again right before the stop) means stopped, and then it must be gone;
anything else (another file, `logman` failing after two retries, an
answer it cannot read) means NOT stopped and reported unresolved. No
remembered start result authorizes a stop. The script thus never stops a
session it cannot show to be its own, at the price of possibly leaving
its own running; such a leftover is the user's to resolve by hand, as the
header says, and ETW's `-MaxFile` cap is the backstop. One race remains:
`xperf -stop` stops by name, so a session of the same name started by
another program in the milliseconds between the check and the stop would
be stopped. Any failed start, unresolved session or failed merge merges
and deletes nothing, names the part files kept, and exits with code 4;
the success line prints only when every attempted session is stopped and
gone, or was never running. ETW sessions outlive the process that
started them: if the script is interrupted before or during its
`finally` block, its sessions keep tracing until ETW's own size limit. A
later run's check 5 then reads each busy session's `Output Location` and
prints a stop command only for a session whose location is, whole, one
of this script's part files; a kernel logger it cannot query or that
writes elsewhere gets none, since `xperf -stop` stops whichever kernel
logger runs. It stops nothing itself.
[`trace-admin.tests.ps1`](trace-admin.tests.ps1) loads the script's
functions without running it and tests them against a mocked `xperf` and
`logman`: 43 cases (70 checks), including the four faults the first
review reproduced (a GPU stop that throws, a failed empty listing, a stop
that returns 1, a session still running) and the three the second review
reproduced (a failed start stopped on an unknown `logman` answer, an
interruption after a start leaving the session unstopped, an extended
filename counted as this run's). This session reproduced the second
review's three on the staged script before fixing them. Seven mutants,
each putting one of those faults back, fail their cases. The third
review's three script faults (two runs with one tag, a session that ends
early, the space during the merge) were reproduced on the staged script
first; four more mutants, one per fix, fail their cases. Cases 34–36
check the last stdout line every run now ends with (see the empty run
below); three mutants (no last line, no catch, a refusal that bypasses
the outcome record) fail them. Cases 37–40 check the size bound after
test-6 (the margin for three caps, the refusal of a cap below 1,024 MB in
the function and the whole script, a size stop seen within 250 ms); four
mutants, one per change, fail them. Case 41 interrupts a real run with a
real Ctrl+C: the script runs in a child pwsh with its own hidden console
and `-TestWaitSeconds 30`, and a second process attaches to that console
and sends CTRL_C_EVENT; on the script as it was before the exit-5 change
it reproduced test-8 without administrator rights (exit 0, "without an
outcome"), and a mutant without `[Environment]::Exit(5)` fails it. Cases
42–43 check the refusal of a start other than `pwsh -File` (six command
lines, and the whole script started with `&`); a copy whose check always
accepts fails them. Not testable
without administrator rights: whether elevated `logman` prints the
kernel logger's and `crossings-gpu`'s `Output Location` as the `-f` path
(A8; if not, nothing is confirmed or stopped, both are reported
unresolved, and the run exits with code 4), a start that collides with a
running kernel logger (A2), the real start, stop, merge and ready file,
the size stop, recovery from an interruption, and a real Ctrl+C during
an elevated start or query. The [test trace of
2026-12-08](#test-trace-of-the-rewritten-script-2026-12-08) has since
confirmed A8 and run the real start, stop, merge and ready file once;
the elevated tests that followed are listed under [Elevated tests ended
2026-12-08](#elevated-tests-ended-2026-12-08).
**Which sessions can be seen, corrected 2026-12-08** (assumption A1 in
the header). Elevated, `logman query -ets` lists the kernel session as
`NT Kernel Logger` (the owner, during the `build-sys-1` trace), so the
script's own check 5 and its after-stop check see it. Not elevated, the
same command lists `crossings-gpu` but never the kernel session (seen
during `build-1`), `logman query "NT Kernel Logger" -ets` is refused, and
the counter category of ETW sessions lists neither. Every non-elevated
"no session left" check made before 2026-12-08 was therefore blind to
the kernel logger; only `crossings-gpu` was really checked. Without
administrator rights, a running or merging trace of this script shows as
a part file that cannot be opened exclusively (checked during the
`build-1` merge, free once it ended); a kernel session started by
anything else stays invisible.
System calls (`-Syscalls`) are traced only in short windows, because
each logs two events. Workloads also run without tracing, but the timing
differences so far (one run each) cannot isolate the tracing's own cost.
Every trace gets `xperf -a tracestats` before it is deleted, and its lost
events and buffers are recorded; a trace without that record has unknown
losses. The DxgKrnl rows are counts of provider events, not yet
calibrated against known GPU work (see the planned calibration below).

**What would become a cross-application call on Tembrafo** is not
established. Since the review of 2026-12-08 `crossings etw` prices each
class of events on its own, as an illustration (one crossing per event at
the boundary probe's means), never as one sum: system call entries;
file requests (Create, Read, Write, SetInfo, QueryInfo, DirEnum,
DirNotify, Flush, FSCTL, Delete, Rename and the path forms; a list not
yet validated against a known call sequence); file cleanup and close
(consequences of a handle's end); and DxgKrnl queue, present and signal
events. Name and rundown records and unknown kinds are counted apart and
not priced. A real price needs a Tembrafo scenario that says which system
calls are common to both designs, which a service request replaces, and
which round trips it adds; the Windows counts cannot bound a service's
fan-out, batching, caching or copying.

**Private data.** The raw counter file names every process on the machine
by image name; a kernel trace also holds file paths. Both stay under
`%TEMP%`, are never copied into the repository or published, and are
deleted once the aggregates are checked. `crossings.exe` filters to the
measured tree before it prints; without `--top` the only names it prints
are image names inside that tree, and with `--top` it prints the image
names of the busiest other programs too (as in the desktop-load results).
The profile report also prints module basenames and the names of the other
processes that accounted for the most waiting in the measured tree.
Only its output goes to [`results/`](results/): counts, times and
executable names, no file paths, no user name and, since 2026-12-08, no
process ids.

## Command

```powershell
$B = "$env:TEMP\crossings-build"; New-Item -ItemType Directory -Force $B | Out-Null
rustc --edition 2021 --test crossings.rs -o $B\crossings_test.exe; & $B\crossings_test.exe
rustc -O --edition 2021 crossings.rs -o $B\crossings.exe
# The pilot: a rustc build as the workload, 5 s before and after.
$f = pwsh -NoProfile -File sample-counters.ps1 -Tag pilot -PreSeconds 5 -PostSeconds 5 `
    -WorkloadExe (Get-Command rustc).Source `
    "-WorkloadArgs:-O --edition 2021 --test properties.rs -o $B\properties_test.exe" `
    -WorkDir ..\capability-model | Select-Object -Last 1
$sampleOk = $LASTEXITCODE -eq 0 -and $f
& $B\crossings.exe $f --workload        # or --machine, --root-pid N, --root-name NAME; --allow-flagged
$sampleOk = $sampleOk -and $LASTEXITCODE -eq 0
# A kernel trace, in an elevated shell, always as its own process with
# pwsh -File: started with & or dot-sourced it is refused, since an
# interrupted run ends its process (exit 5), which would close that shell.
pwsh -NoProfile -File trace-admin.ps1 -Tag idle-1 -Seconds 120 -CheckOnly
pwsh -NoProfile -File trace-admin.ps1 -Tag idle-1 -Seconds 120
# Dump it (no administrator rights) and aggregate; deleting is the step below.
$x = 'C:\Program Files (x86)\Windows Kits\10\Windows Performance Toolkit\xperf.exe'
$t = "$env:TEMP\crossing-rates\idle-1"                        # this run's trace, by its tag
& $x -i "$t.etl" -a tracestats      # lost events and buffers: write both down
$traceOk = $LASTEXITCODE -eq 0
& $x -i "$t.etl" -o "$t.csv"
# 262403: xperf's return after "invalid data events have been encountered"
# (every trace so far; meaning not established). Accepted for the dump only,
# and then the trace is deleted only after the completeness check below has
# passed and is recorded: set $dumpChecked = $true by hand at that point.
$dumpWarned = $LASTEXITCODE -eq 262403
$dumpChecked = $false
$traceOk = $traceOk -and $LASTEXITCODE -in 0, 262403
& $B\crossings.exe etw "$t.csv" --machine   # or --root-start PID SAMPLER_PID, --root-name NAME
$traceOk = $traceOk -and $LASTEXITCODE -eq 0
# The scripts' tests, no administrator rights, nothing traced:
pwsh -NoProfile -File trace-admin.tests.ps1; pwsh -NoProfile -File sample-counters.tests.ps1
pwsh -NoProfile -File readme-commands.tests.ps1   # this block's guarded delete
```

Deleting is a separate step, typed by hand only after the aggregate and
the loss record are saved under `results/` and checked; the block above
deletes nothing. PowerShell runs each pasted line even after a native
command failed, so each delete is guarded by the exit codes recorded
above: a failed or skipped step (a full disk during the dump, an
analysis that refuses a layout or a flagged window) leaves the variable
false or unset, and the files are kept. Delete this run's files only,
never the whole folder: it can hold another tag's unprocessed trace, a
sampler's CSV, or part files kept after a failed merge.

For Meridian, check the [pre-capture choice](#planned-runs-proposed)
before deleting the system-call trace and dump. If the owner included the
slow-frame analysis, check its saved aggregate or documented inconclusive
result too. The generic delete command cannot check that step.

When the dump returned 262403, the trace is deleted only after a
completeness check has passed and is written into the run's results
file; then type `$dumpChecked = $true` and the delete line. The check
compares like with like: per event class used for pricing (system
calls, file events, GPU submissions, context switches), xperf's own
count from `tracestats` against the dump rows of that class that carry a
timestamp; plus the number of dump lines without a timestamp, counted
apart (xperf's own messages and continuation lines of multi-line text
fields, not events), and the first and last timestamps against the
trace's start and stop. A mismatch in any priced class keeps the trace.
The analyzer's `events` and `malformed rows` are not this check: an
event with a timestamp can also be counted as malformed, so the two
overlap (review 2026-12-09).

```powershell
# This run's sampler files (the CSV and, if a workload ran, its .stdout.txt and .stderr.txt):
if ($sampleOk) { Remove-Item -LiteralPath $f, ($f -replace '\.csv$', '.stdout.txt'), ($f -replace '\.csv$', '.stderr.txt') -ErrorAction SilentlyContinue } else { "sampler or analysis failed or did not run: files kept" }
# This trace and its dump:
if ($traceOk -and (-not $dumpWarned -or $dumpChecked -eq $true)) { Remove-Item -LiteralPath "$t.etl", "$t.csv" } elseif ($traceOk) { "the dump returned 262403 and no completeness check is recorded: trace kept" } else { "tracestats, dump or analysis failed or did not run: trace kept" }
```

`-WorkloadArgs:` must be written with the colon, or `pwsh -File` takes an
argument that starts with `-` for one of its own.

`trace-admin.ps1` ends every run with the stdout line `trace-admin ended:
exit N (outcome)`. Exit codes: 0 merged, or checks passed with
`-CheckOnly`; 1 an unexpected error (its message on stderr); 3 refused
before anything started; 4 not merged (a failed or incomplete capture, an
unresolved session, too little space or a failed merge; part files
kept); 5 interrupted, for example by Ctrl+C (sessions stopped where shown
to be this run's, no merge, part files kept).

## Counter pilot, 2026-12-07

At about 20:53–20:55, with the orchestration session's go: three runs of
a single-file `rustc -O --test properties.rs` build of the
[capability model](../capability-model/README.md), and 30 s with no
workload. "Idle" is relative: the discord-wrapper lane was busy, one to
three `cargo` or `rustc` processes of another lane ran, and about 12
`claude`, 51–53 `chrome`, 15 `pwsh` and 3 `codex` processes were up
(361–374 processes in all); free memory 11.5–14.8 GB. A fourth run, the
first, failed to start its workload (its arguments reached rustc as one
string; `workload_exit` 1) and is kept only for the sampler's cost. Its
tree rows describe no workload. It was analysed without comment on
2026-12-07; its aggregates now carry a `FLAGGED` line, and since
2026-12-08 `crossings.exe` refuses such a window unless `--allow-flagged`
is given (review of 2026-12-08).
[Aggregates](results/2026-12-07-counter-pilot.txt).

| Run | Tree seen | Tree CPU | Context switches | I/O ops (read / write / other) | Page faults | Machine system calls/s |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | rustup, rustc | 2.06 s | 367 | 18 / 0 / 1,357 | 46,177 | 210,381 |
| 2 | rustup, rustc | 2.14 s | 540 | 18 / 0 / 1,382 | 48,738 | 195,780 |
| 3 | rustup, rustc, link | 4.89 s | 1,133 | 241 / 36 / 2,420 | 83,031 | 293,113 |
| No workload, 30 s | — | — | — | — | — | 138,251 |

- **The tree is found and nothing else is named.** `rustup`, the
  toolchain shim, starts `rustc`, which starts `link`. Each build took
  about 2 s.
- **Short processes slip between readings.** Only run 3 caught the
  linker, and with it the tree's CPU time was 4.89 s against
  2.06–2.14 s. A process that lives less than one interval is missed, and
  so is the last interval of every process that exits. A build runs many
  short processes, so its counts need the kernel trace. The counters are
  not a strict lower bound either: until 2026-12-08 their tree rule
  could also merge a replacement process or adopt an unrelated child
  (see "A correction found in these runs").
- **Illustration only:** 1,400–2,700 I/O operations priced at 985 ns
  each would be 0.05–0.09 % of one core over the window (*assumption:*
  every I/O operation becomes one cross-application round trip, which
  is not established; see "What would become a cross-application
  call").
- **The machine's system calls cannot be attributed at this level.**
  138,000 per second with no workload and 196,000–293,000 during the
  builds, at 189 ns each, are 2.6–5.5 % of one core, but how many of them
  the build made needs the kernel trace.
- **The sampler costs about a quarter of one core**: 0.61–0.72 s of CPU
  over windows of 2–3 s, and 5.94 s over 30 s (19.7 %). It is never part
  of the measured tree, but it adds to the whole-machine rows.

## Test trace, 2026-12-07

The owner ran `trace-admin.ps1` in an elevated shell at 21:43:37–21:44:08:
`-CheckOnly`, then 30 s without system calls (`-Tag test-1`). It printed
every check, both stop commands, "bound reached: time", "both sessions
stopped" and the merged file, 196 MB; no warning. At 21:46 the
orchestration session found no kernel, `crossings-gpu` or WPR session
running and only the merged file left. `xperf -a tracestats` reports 0
lost events and 0 lost buffers. The start, the stop and the merge are
therefore tested; the size bound is not, since the run stopped on time.

**The trace part of the analysis** ([`etw.rs`](etw.rs), `crossings etw`)
was written against this trace's dump. `xperf -i x.etl -o x.csv` (no
administrator rights needed) writes a text dump in the system's ANSI code
page, with a header that lists every event's columns; the code takes each
column's position from that header, requires the same position in every
version of an event, and refuses a counted event without a process
column. Four tests cover it; a build that also counts completions
(`FileIoOpEnd`) and one that counts switches from the idle process as
cross-process switches each fail a test. The dump of the 196 MB trace is
376 MB and is read in about 1.4 s.

**What the keywords give.** The kernel session gives process and thread
rundowns and starts, context switches with both sides, file operations
with the issuing process (and `FileIoOpEnd` completions, not counted),
disk I/O and virtual memory. The DxgKrnl session gives, per process,
command-buffer submissions (`QueuePacket/win:Start`), presents
(`Present/win:Info`), CPU-side signals
(`VidSchiSignalSynchronizationObjectFromCpu`), and profiler entries
(`Profiler/win:Start`) whose function is a number only; one kernel call
can log several nested entries, so they are reported apart, not as
crossings. 80,479 of 2,022,532 events were not decoded by xperf (one
classic event class).

**Whole machine, 30 s, nothing measured in particular**
([aggregates](results/2026-12-07-test-trace.txt)): 8,036 context
switches per second into non-idle threads, 2,343 of them from another
process; 1,325 file operations, 43 disk I/Os, 1,442 GPU submissions, 47
presents and 868 CPU-side GPU signals per second, as provider-event
counts not yet calibrated against known GPU work. Priced as one round
trip each, purely as an illustration, 3,681 per second would be 0.36 % of
one core at 985 ns.
The desktop compositor alone logged 550 GPU queue events per second and no
file operations, consistent with per-process attribution; that each event
belongs to the process named in its column is not yet validated for
asynchronous or interrupt-time work. The
trace time, 32.44 s, includes the start and end rundowns.

**File size.** 196 MB for 30 s without system calls: about 800 MB for
the 120 s idle run, and a build that writes many files could reach the
2,048 MB default within its 2–3 minutes, more with system calls. When a
part file reaches the cap minus max(5 %, 768 MB) (95 % until test-6,
below), the script stops both sessions ("bound reached: size"), so the
trace covers less than the requested time. That stop is a safety net
that leaves a partial sample; a build trace sizes the cap so the time
bound comes first. Rates over the covered time stay valid, but only if their
denominator is the covered time (see "Traced builds" for the dump span
versus the workload's lifetime), and totals per build would be partial
and are then reported as such. The 2026-12-08 build traces therefore ran
the whole build without system calls (B1) and system calls only in a
window (B2). With system calls B2 logged about 40 MB per second, so a
whole build of about 100 s with its margins needs about 6 GB in the
kernel part; `-MaxFileMB` allows up to 8,192 since the third review of
2026-12-08 (it was 4,096), and check 4 then asks for 20 + 4 × 8 GB free.

## Desktop load, 2026-12-07

Planned as the idle baseline; it is not one. The owner ran two traces in
an elevated shell, `idle-1` (21:51:32–21:53:34, 120 s, no system calls)
and `idle-sys-1` (21:54:08–21:54:40, 30 s, with system calls), with "quite
a lot of things open", and he was answering the orchestration session
until about 21:53. Both are labelled **ordinary desktop load, many
applications open, user active**, and neither is subtracted from a
workload as a clean floor. Both ended on time with 0 lost events and 0
lost buffers by `xperf -a tracestats` (909 and 632 MB). This session then sampled counters for
120 s (22:03:55–22:05:56) with no trace running.
[Aggregates](results/2026-12-07-desktop-load.txt).

The system-call trace names the events `SysCallEnter` and `SysCallExit`,
with the calling process and, without symbols, only the kernel module of
each service: `ntoskrnl.exe` or `win32k.sys`. `crossings` counts the
entries, splits them by module, and lists the busiest image names
(`--top`).

| Per second, whole machine | `idle-1` (121.8 s) | `idle-sys-1` (31.6 s) |
| --- | --- | --- |
| System calls | not traced | 187,256 (ntoskrnl 131,517; win32k 55,738) |
| Context switches into non-idle threads | 11,852 | 21,236 |
| File operations | 2,205 | 6,760 |
| GPU submissions / presents / CPU-side signals | 3,506 / 92 / 1,916 | 3,869 / 94 / 1,982 |
| Illustration: file operations, submissions, presents and signals as one round trip each | 7,720 | 12,705 |
| … at 189 ns per system call | — | 3.5 % of one core |
| … at 985 ns per round trip | 0.76 % of one core | 1.25 % of one core |

The counter sample ten minutes later counted 137,064 system calls per
second (2.6 % of one core at 189 ns) without a trace running.

- **The busiest programs** in `idle-sys-1`, by image name: Task Manager,
  52,185 system calls per second, 88 % of them into `win32k.sys`, and
  2,306 GPU submissions per second; Chrome's 52 processes, 30,620; the
  28 `pwsh` processes (other sessions' tool shells), 28,548 and 2,723
  file operations; Windows Update's scanner, 10,440; Defender, 8,167;
  xperf's own four processes, 7,944; the desktop compositor, 7,257; the
  11 `claude` processes, 7,050. Task Manager alone, open on the desktop,
  would cost about 1 % of one core in system calls at 189 ns.
- **Some events belong to no application.** The kernel logs part of the
  GPU work in interrupt context, under the idle process: 1,062 would-be
  round trips per second in `idle-1`. They are in the whole-machine
  figures; a process tree never includes them.
- **The tracer's own load is visible.** xperf's processes made 7,944
  system calls per second, about 4 % of the traced machine's calls. The
  cost of logging each event inside the kernel is not separable here,
  and the build's runs did not separate it either (see "Traced builds").
- **What symbols would add.** Without them a `win32k.sys` call is only
  "graphics or windowing". The GPU events cover the graphics kernel's
  submissions, presents and signals per process, so the gap matters only
  if Meridian makes many more `win32k.sys` calls per frame than GPU
  events; then names would tell graphics calls from window and input
  calls.

## Untraced builds, 2026-12-07

Three counter-only runs of the build below (B0, B3, B4) at 22:43–22:49,
with the orchestration session's go, one after another, each from an
empty `CARGO_TARGET_DIR` deleted afterwards. The owner was away and the owner's
Discord reader closed; alongside ran 12 `claude` and 4 `codex` processes,
about 395 in all, and no other `cargo` or `rustc`. Free memory before
each build was 14.2–14.3 GB. All three exited with code 0 and compiled
152 packages. [Aggregates](results/2026-12-07-build-counters.txt).

| Run | cargo's time | Window | Processes seen in tree | Tree CPU (cores) | I/O ops (read / write / other) | Context switches (tree) | Machine system calls/s | Lowest free memory |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| B0 | 1 m 34 s | 96.2 s | 333 | 585.3 s (6.09) | 46,157 / 81,854 / 1,900,998 | 1,392,241 | 239,527 | 12,016 MB |
| B3 | 1 m 29 s | 91.0 s | 321 | 583.6 s (6.41) | 47,100 / 80,372 / 1,874,288 | 1,318,542 | 228,763 | 12,304 MB |
| B4 | 1 m 30 s | 92.0 s | 322 | 583.3 s (6.34) | 46,406 / 79,910 / 1,943,071 | 1,489,509 | 237,309 | 12,222 MB |

- **The spread is small.** cargo's time 89–94 s, the first build
  the slowest (whether the OS file cache was cold was not recorded); tree CPU 583–585 s; I/O operations 2.00–2.07
  million. The tree held `cargo`, `rustup`, about 100–113 `rustc`, about
  200 `cl` (the C compiler for the bundled SQLite and other C code), 5–9
  `link`, build scripts and `git`.
- **Memory.** The machine's free memory fell by about 2.0–2.2 GB at its
  lowest, build and sampler together.
- **I/O counts.** About 21,000–22,500 I/O operations per second,
  13,200–13,600 per package. *Illustration only:* at 985 ns each they
  would be 2.1–2.2 % of one core, or 0.34–0.35 % of the build's own CPU
  time.
- **System calls, estimate.** The machine made 229,000–240,000 system
  calls per second during the builds, against 137,064 in the counter
  sample at 22:04 with no build. *If* the whole difference is the build's
  (the baseline was taken at another time, with other sessions' work),
  that is 92,000–102,000 per second, which at 189 ns are 0.27–0.32 % of
  the build's CPU time. B2's trace will attribute them.
- **Not bounds.** Processes that start and end between two samples are
  not seen: 152 packages compiled, but only 101–113 `rustc` processes
  were sampled, which biases the totals down. The tree rule of the time
  could also add an unrelated child or merge a replacement process,
  which biases them up (review of 2026-12-08), so these counts bound
  nothing strictly; the trace (B1) gives the build's totals.
- **The sampler** took 20.1–20.3 % of one core.

**A correction found in these runs.** The first analysis attributed
processes to the tree by creator pid alone. Windows reuses pids, and B3's
"tree" then included `codex`, `node`, `node_repl` and `cmd` processes
that had run since before the build: one of them named as its creator a
long-dead pid that a build process received later. B0's included `bash`
and two `pwsh`. The same rule merged build processes that reused a pid,
so it also undercounted the tree (B0: 284 processes, 163 `cl`, against
333 and 203 now). The figures above come from the rule of 2026-12-07:
an instance is a pid with the same name and creator over consecutive
samples, and a child joins only if its creator pid belongs to a tree
instance seen no later than the child and alive at the child's first
sample or the one before. The review of 2026-12-08 showed two faults it
leaves (a replacement with the same pid, name and creator between two
samples is merged; a child first seen after its creator's pid was reused
is adopted), reproduced both, and the rule now uses creation times
instead (see "Method"); the raw files of these runs are deleted, so
they cannot be re-analysed. The pilot's trees were analysed with the
first rule.

`etw.rs` got an instance rule on 2026-12-08 before the traces below were
analysed, and the review of the same day found three faults in it: an
instance kept receiving events after its `P-End`; `--root-pid` selected
every instance with the numeric pid, not only the one the sampler
started; and a start-rundown process could link to a rundown parent
created after it. Each was reproduced on a synthetic dump and fixed:
events after a `P-End` are counted as unattributed (the tool lists them),
`--root-start PID SAMPLER_PID` selects the one `P-Start` of that pid
whose creator is the sampler and refuses zero or several matches, and
rundown ancestry is left unresolved, since the dump gives no creation
times for rundown processes (a tree may still start at a rundown
process by name). The tool's 20 tests pass, 9 of them for the trace
part; five mutants of the trace part each fail one.

The third review of 2026-12-08 found four more faults in `etw.rs`, each
reproduced by a test that failed first: `--root-name` also selected a
placeholder instance holding events after a process's end; the tree's
count covered every selected process while its rate used the root's
lifetime alone (a child outliving the root was charged to it); a
counted event whose header lacked a column the code reads was counted
as zero (two `CSwitch` records with a renamed column gave 0 switches);
and malformed rows were dropped silently. Now names select only real
instances; the tree's rates are per second of the span from the root's
start to the last end of any process in the tree (to the trace's end if
one end is not in the trace), and the report names that span; a missing
required column refuses the dump, naming the event and the column;
malformed rows are counted in the output; and a line says whether the
root's `P-Start` and `P-End` are both in the trace, the condition for a
whole-workload trace. With the counter-side fixes the tool has 29 tests;
seven mutants, one per review fault (three counter-side, four here),
each fail exactly the test for that fault. The changed
parsing is tested on synthetic dumps only; the real dumps were deleted.
After the owner's review of 2026-12-08 (finding 4) the report also
prints the tree's scheduled CPU time from context switches: each
thread's time from its switch-in to its next switch-out, charged to the
process instance it was switched in for, idle threads excluded, a thread
still running at the last event counted up to it, and the switch-outs
without a switch-in (time before the trace, not counted) and the
dropped double switch-ins reported. Each price is then also given as a
share of that time. It needs the `New TID` and `Old TID` columns of the
CSwitch layout, named as in the synthetic dumps; whether a real dump
names them the same was not checked, since none is kept. Without them it
prints "unavailable", so the first real trace shows it. One more test
(30 in all), which failed on its assertion before the code existed; two
mutants (idle threads counted, threads still running dropped) each fail
only that test. Untested on a real dump.

## Traced builds, 2026-12-08

The same build twice more, with the orchestration session's go, the
owner running `trace-admin.ps1` elevated and the sampler starting cargo
2–3 s after the trace's GPU session appeared. The owner's Discord reader
(`singularity-desktop.exe`) was open: it started at 06:49:13 and ran
through both builds (06:59–07:05; an earlier version of this section and
of the aggregates said it was closed). It does not touch the tree
figures, but every machine-wide figure includes it, and so does the
provisional system-call sum below; its share cannot be given, since the
aggregates name only the build tree and the traces are deleted.
Alongside ran 12 `claude` and 4 `codex` processes (439–450 in all), no
other `cargo` or `rustc`; free memory 10.3–10.7 GB before each build,
about 3.5 GB less than before the untraced builds.
[Aggregates](results/2026-12-08-build-traces.txt).

**Trace quality: unknown.** An earlier version of the aggregates said
"0 lost events reported by the script". That was stated without a
source: `trace-admin.ps1` reports no losses, no `xperf -a tracestats`
was run on these two traces, and they are deleted, so their lost events
and buffers are unknown. xperf could not decode 188,827 and 162,897
events (one classic class); events it cannot decode are not lost events.

| Run | Trace | Stop | Build traced | cargo's time |
| --- | --- | --- | --- | --- |
| B1 | `build-1`, 180 s, no system calls, 1,874 MB | time | whole build: cargo's `P-Start` at 4.1 s, `P-End` at 102.3 s | 1 m 38 s |
| B2 | `build-sys-1`, 60 s, with system calls, 2,427 MB | time | first 57.4 s of 93.9 s (61 %): `P-Start` at 3.5 s, no `P-End` | 1 m 33 s |

The first B1 attempt stopped before cargo started, on a failed `logman`
poll (the sampler then polled `logman`; since the review it waits for a
ready file instead); its CSV was deleted and nothing was built. Each
sampler run also met one such failure later and retried it.

**Which processes were counted.** Both traces were analysed with
`--root-pid`, which selected every instance holding the workload's pid,
not only the one the sampler started, and `etw.rs` then still gave a
process's later events to it after its `P-End` (see "A correction found
in these runs"). Whether either fault touched these two traces cannot be
checked, since they are deleted. The trees found held only build images,
which makes an unrelated root unlikely but does not exclude it.

**The whole build, from B1** (152 packages, 98.1 s). The per-second
rates in the aggregates are over the whole dump span, 182.53 s,
including the time before and after the build and the rundowns; over the
build's own 98.15 s, B1's 4,307,734 file events are about 43,900 per
second, not 23,600.

| Per build | Count | Per package |
| --- | --- | --- |
| Processes | 536 (188 `rustc`, 258 `cl`, 40 `link`, 12 `lib`, 16 `git`, 18 build scripts, `cargo`, 2 `rustup`, 1 `conhost`) | 3.5 |
| File events (every `FileIo` event but `OpEnd`) | 4,307,734 (Create 1,414,950; Cleanup 859,051; Close 850,135; DirEnum 737,300; QueryInfo 216,045; Write 113,155; Read 100,751; FSCTL 6,550; 9,797 of other kinds not kept in the aggregates) | 28,340 |
| Disk I/Os | 12,401 | 82 |
| Virtual-memory operations | 982,159 | 6,462 |
| Context switches in (from another process) | 2,659,890 (1,415,566) | 17,499 (9,313) |
| DxgKrnl queue / present / CPU-side signal / profiler events | 0 / 0 / 2,026 / 80,991 | — |

The counters of the same run saw 339 processes and 594.3 s of tree CPU
(5.95 cores), so they miss about a third of the processes. That CPU time
is used below as the build's CPU time, but it is not validated: missed
processes push it down, and the counter tree rule of the time could also
push it up. Free memory fell to 8,285 MB at its lowest.

**System calls, from B2.** In the traced 57.4 s the build's tree made
12,943,112 system calls (12,939,602 into `ntoskrnl.exe`, 3,510 into
`win32k.sys`), 54 % of the machine's 24.1 million in the trace; over the
build's covered 57.4 s that is about 225,500 per second (the aggregates'
208,784 is over the 61.99 s dump span). The same window holds 534
processes and 4,276,500 file events, 99 % of B1's whole-build count; that
compares B2's part with B1's whole and says nothing certain about what
B2's own tail did. After the trace, the machine made 124,549 system calls
per second (B2's counters), about the desktop level of 2026-12-07.

**12.94 million is the attributed count; 17.46 million is a provisional
sum**, not an upper bound: it adds every machine-wide call the counters
saw in the last 36.3 s to the traced part, but the counter interval was
split at 57.6 s, not at the kernel trace's exact end, on no shared clock,
so calls in the seam may be missing, and the sum's validity also rests on
the attribution and trace completeness above. A defensible ceiling needs
the trace's end and the workload's exit on one clock and the counters'
raw values at or before the one and at or after the other.

**Priced, as an illustration only.** Which Windows events a Tembrafo
build would turn into service round trips is not established (see "What
would become a cross-application call"), so the rows below are kept
apart and show how the answer moves with the mapping. Two different
comparisons answer two different questions (corrected 2026-12-08 after
the third review; an earlier version gave only the first and called it
the cost of walls):

- **What the mitigations cost**: the same crossings, kept, with policy A
  and the TSA microcode (189.1 ns per system call, 984.5 ns per round
  trip) against no mitigation (20.5 / 160.5 ns). This prices the
  mitigations, not the walls.
- **What the wall-less path would save**: each crossing it replaces
  becomes a call in the same space, about 1.1 ns (the bare-metal direct
  call, 1.14 ns; [boundary probe](../boundary-probe/README.md)), against
  the walled crossing with the mitigations a hostile domain needs on this
  machine (189.1 / 984.5 ns). This is the comparison behind the
  [two application paths](../../research/isolation/application.md#option-d-two-application-paths).

Which crossings each design keeps or replaces:

| Design | System calls | Requests to a service (here: file events) |
| --- | --- | --- |
| Walled app, policy A + TSA | kept, 189.1 ns | kept, round trip 984.5 ns |
| Walled app, unmitigated (not safe for a hostile domain; reference only) | kept, 20.5 ns | kept, 160.5 ns |
| Wall-less app, kernel still walled | kept, 189.1 ns | replaced by a call, 1.1 ns, if the service is in the same space |
| Wall-less app in the kernel's space (an [open question](../../research/isolation/application.md#open-questions-for-the-next-steps)) | replaced by a call, 1.1 ns | replaced by a call, 1.1 ns |

Both as a share of the build's counter CPU time, 594.3 s (not validated,
above):

| Row (B1/B2 counts) | Mitigation cost (189.1 − 20.5 / 984.5 − 160.5 ns) | Wall-less saving (189.1 − 1.1 / 984.5 − 1.1 ns) |
| --- | --- | --- |
| System calls: 12.94 M attributed – 17.46 M provisional | 2.18–2.94 s, 0.37–0.50 % | 2.43–3.28 s, 0.41–0.55 % |
| File events as one round trip each: all 4,307,734 rows | 3.55 s, 0.60 % | 4.24 s, 0.71 % |
| … without `Close`: 3,457,599 | 2.85 s, 0.48 % | 3.40 s, 0.57 % |
| … without `Cleanup` and `Close`: 2,598,548 | 2.14 s, 0.36 % | 2.56 s, 0.43 % |

The rows overlap: a Windows file operation is itself a system call, and
the probe's 984.5 ns round trip already includes entering and leaving the
kernel. Where both rows apply, two accounting rules bound the sum
(added after the owner's review of 2026-12-08, which found the earlier
sums assumed only the first):

- **Additive**: every file round trip is a crossing in addition to every
  counted system call (calls × system-call price + file events ×
  round-trip price).
- **Replacement**: each file round trip replaces one of the counted
  system calls, so only calls − file events remain priced as system
  calls. This is also only a model: a Windows close produces both a
  `Cleanup` and a `Close` event from one call, so the rows with them
  overstate the calls replaced.

With the kernel still walled only the file rows count and the rules do
not differ. Sums for the wall-less app in the kernel's space, same inputs
(B2's calls, B1's file events and CPU time; two runs, see below):

| System calls | File events | Saving, additive | Saving, replacement | Mitigation cost, additive | Mitigation cost, replacement |
| --- | --- | --- | --- | --- | --- |
| 12.94 M attributed | all 4,307,734 | 1.12 % | 0.99 % | 0.96 % | 0.84 % |
| 12.94 M attributed | without `Close` | 0.98 % | 0.87 % | 0.85 % | 0.75 % |
| 12.94 M attributed | without `Cleanup` and `Close` | 0.84 % | 0.76 % | 0.73 % | 0.65 % |
| 17.46 M provisional | all 4,307,734 | 1.27 % | 1.13 % | 1.09 % | 0.97 % |
| 17.46 M provisional | without `Close` | 1.12 % | 1.02 % | 0.97 % | 0.88 % |
| 17.46 M provisional | without `Cleanup` and `Close` | 0.98 % | 0.90 % | 0.86 % | 0.78 % |

*Superseded 2026-12-09:* the 17.46 M provisional rows below are
withdrawn and the sums are replaced by the whole-build pricing in
[Idle baseline and whole-build traces](#idle-baseline-and-whole-build-traces-2026-12-09);
this section is kept as recorded.

**Wall-less saving:** with the kernel still walled, 0.43–0.71 %, below
the 1 % yardstick. In the kernel's space, 0.84–1.27 % additive and
0.76–1.13 % with replacement: under both rules the scenarios fall on
either side of the yardstick, and the rule alone moves the attributed
all-rows example from 1.12 % to 0.99 %, across it. **Mitigation cost**:
0.73–1.09 % additive, 0.65–0.97 % with replacement. These are scenarios
from two builds, B1 for file events and CPU time and the first 57.4 s of
B2 for system calls (17.46 M adds the machine's calls in B2's remaining
36.3 s, background included), not a measured range of one build. The
earlier headline "at most about 1.1 %" is withdrawn as
a bound; the review of 2026-12-08 reproduced its arithmetic, but it is a
calculation under unverified mappings, not a measured ceiling. The
range 0.73–1.09 % given before as the price of walls was the cost of the
mitigations, not the saving of the wall-less path.

- **The GPU:** the build's tree logged no DxgKrnl queue or present
  events, but 2,026 CPU-side signals and 80,991 profiler entries, not yet
  explained; the GPU events are uncalibrated provider counts (see the
  planned calibration).
- **Tracing's own cost** is not separable: untraced builds took 89–94 s
  (cargo), the traced ones 93–98 s, one run each, with less free memory.

**What this does not show.** Rates on Windows only approximate a build on
Tembrafo, where a file service could batch or cache what Windows does
per call; the share is of CPU time, not of wall time; and one build of
one project is one workload.

## Test trace of the rewritten script, 2026-12-08

The admin script as rewritten after the second review, run by the owner
in an elevated shell at 13:41 with the orchestration session's go:
`-CheckOnly`, then 30 s without system calls (`-Tag test-2`), no sampler
and no workload. Its printed lines (read from the owner's screenshot by
the orchestration session): for both sessions "start returned 0" with
`logman` showing this run's part file, "all sessions confirmed", the
ready file, "bound reached: time" after 30.3 s, both sessions "stopped;
logman no longer lists it", "every attempted session is accounted for",
and the merged file, 151 MB. Afterwards only the merged file was left.
`xperf -a tracestats` reports 0 lost events and 0 lost buffers.

So **A8 holds** for both sessions: elevated, `logman` prints one `Output
Location` field whose path is the part file xperf was given, and the
ownership check confirmed both. The real start, the stop of each session
after its re-check, the merge and the ready file have now run once.
Untested at that point: a start that collides with a running kernel
logger (A2), the size stop, recovery from an interruption, and a real
Ctrl+C; see [Elevated tests ended
2026-12-08](#elevated-tests-ended-2026-12-08) for what was tested later.

As a tool check, `crossings etw --machine` read the 329 MB dump; its
whole-machine totals are in the
[aggregates](results/2026-12-08-test-trace-2.txt) (8,407 context
switches, 2,128 file requests, 1,601 cleanups and closes and 413
`QueuePacket` events per second). They describe the machine as it was,
not a workload, and are not compared with test-1. The trace and its dump
were deleted.

**test-3, after the third review** (14:28, 30 s, no system calls; the
owner, elevated): the fixed script printed exactly the predicted lines,
merged 129 MB, 0 lost events and buffers, and left only the merged file
(no part, ready or lock file). Its dump was the first real one read by
the parser as fixed: no required column missing; the 212 rows counted
as malformed were checked by kind before deletion (199 xperf messages
inside the dump, 11 continuation lines of text fields with a line break,
2 disk writes by process "Unknown (-1)"), none of them a counted file,
GPU or switch event ([aggregates](results/2026-12-08-test-trace-3.txt)).

**test-4, the run lock** (14:34, 60 s): while it traced, the owner
started the same command with the same tag in a second elevated window;
it printed "REFUSED: another trace-admin run holds …\trace-admin.lock;
wait for it to end. Nothing was checked or started." The first run went
on unaffected: both sessions stopped, merged 364 MB, stop reason time,
0 lost events and buffers, only the merged file left. It was deleted
without analysis.

**test-5, a session that ends early** (18:51, 60 s): while it traced, the
owner checked in a second elevated window that crossings-gpu wrote
test-5.gpu.etl and stopped it by hand. After 60.5 s the script stopped
the kernel logger, warned that crossings-gpu "ended early, so its part
file does not cover the whole capture", printed that every attempted
session was accounted for, and ended with "NOT MERGED: the capture failed:
crossings-gpu ended before the stop; the capture is incomplete", keeping
both part files. tracestats on the kept parts: the GPU part covers 12.8 s
(ends 18:51:45.9), the kernel part 63.2 s; 0 lost events and buffers in
each. Both were deleted without analysis.

**test-6, the size bound** (20:14, -Seconds 120 -MaxFileMB 50): not as
predicted. The script stopped after 6.0 s with "bound reached: size
(…test-6.kernel.etl)" (predicted 15–20 s from the mean rate of test-5's
kernel part, 3.3 MB/s), and the kernel logger had already ended by
itself: "WARNING: NT Kernel Logger: confirmed earlier, but no longer
running before the stop", then "NOT MERGED: the capture failed: NT Kernel
Logger ended before the stop", parts kept, last line "trace-admin ended:
exit 4 (not merged)". `logman query -ets` afterwards listed neither
session. The kept kernel part was exactly 50.00 MB (52,428,800 B); xperf
reported 54 lost buffers in it and exited with 112 (disk full). The GPU
part (26 MB) had none. So, in sequential mode, ETW ends the kernel
session when its file reaches `-MaxFile`, and here the file passed from
below 95 % of the cap (47.5 MB) to the cap between two of the script's
once-a-second checks; the first seconds, with the start-up rundown, grow
faster than the mean. The script reported this correctly as an
incomplete capture. Not yet shown: a run that stops on size before the
cap and then merges. A 5 % margin is 2.5 MB at this cap; at the planned
7,168 MB it is 358 MB, still less than the kernel session's 512 MB of
buffers (`-MaxBuffers 512`, 1 MB each). Both parts were deleted. Changed
after test-6 (orchestration session's decision): the bound is the cap
minus max(5 %, 768 MB), checked every 250 ms, a cap below 1,024 MB is
refused, and the build traces size the cap so the time bound comes
first.

**test-7, a size stop that merges: prediction written before the run**
(2026-12-08, after the size-bound change above). Command:
`trace-admin.ps1 -Tag test-7 -Seconds 300 -Syscalls` with the default
`-MaxFileMB 2048`, so the size bound is 1,280 MB (1,342,177,280 B). Rate
from `idle-sys-1` (632 MB in 31.6 s, both parts, busy desktop): about
18 MB/s for the kernel part, plus the faster start-up rundown seen in
test-6. Predicted: "bound reached: size (…test-7.kernel.etl)" after
about 70 s (40–120 s if the desktop is quieter or busier; never the
300 s time bound); both sessions stopped while still running (no "ended
early"); kernel part at most 2,048 MB and most likely 1.3–1.5 GB once
the buffers are written; GPU part 100–300 MB; merged; last line
"trace-admin ended: exit 0 (merged)"; 0 lost buffers and events in the
merged file. Would refute the margin: "ended early" for the kernel
session, a kernel part at exactly 2,048 MB, or lost buffers.

**test-7, result** (20:25:48–20:28:44): the size stop merged. "bound
reached: size (…test-7.kernel.etl)" after 175.9 s, outside the predicted
40–120 s: the kernel part grew at about 7.3 MB/s (1,280 MB in 176 s), not
18, on a quieter desktop than `idle-sys-1`'s, so the rate prediction was
wrong. As predicted: both sessions "stopped; logman no longer lists it",
no "ended early", "wrote …test-7.etl (1 647 MB); stop reason: size", last
line "trace-admin ended: exit 0 (merged)"; tracestats on the merged file:
0 lost buffers, 0 lost events, 20:25:47.6–20:28:47.0. The part sizes are
not known (the merge deletes them); the merged 1,647 MB is within the
predicted 1.4–1.8 GB. `logman query -ets` afterwards listed neither
session, and no longer listed the GUID session ECCB175F-… seen after
test-6. The merged file was deleted without analysis.

**test-8, Ctrl+C during tracing** (20:31, -Seconds 120): predicted
beforehand from a non-elevated check (a [powershell] runspace stopped
with `.Stop()` during `Start-Sleep` ran neither `catch` block but both
`finally` blocks to the end, with Write-Host, Write-Warning, native
commands, `logman` and `Remove-Item` working there). The owner pressed
Ctrl+C about 10 s after "tracing from 20:31:17.840". As predicted: no
"stopping at" line, both sessions "stopped; logman no longer lists it",
the accounted-for line, no merge and no NOT MERGED line, both part files
kept (kernel 58 MB, GPU 35 MB, each 0 lost buffers and events, ending
20:31:30–31), last line "trace-admin ended: without an outcome
(interrupted, for example by Ctrl+C)". `logman query -ets` afterwards:
neither session. Not predicted, and a defect: `$LASTEXITCODE` was 0, so
an interrupted run that merged nothing reads as a success to anything
that checks only the exit code. The parts were deleted. Changed after
test-8 (orchestration session's go): with no recorded outcome the main
part's `finally` block writes "trace-admin ended: exit 5 (interrupted,
for example by Ctrl+C)" and ends the process with
`[Environment]::Exit(5)`; since that ends the whole process, a start
other than `pwsh -File` is refused (check 1).

**test-9, Ctrl+C again on the changed script** (22:11, -Seconds 120):
predicted as test-8 except for the last line and the exit code. The
owner pressed Ctrl+C about 13 s after "tracing from 22:11:49.202". As
predicted: no "stopping at" line, both sessions "stopped; logman no
longer lists it", the accounted-for line, no merge and no NOT MERGED
line, both part files kept (kernel 65 MB, GPU 39 MB, each 0 lost buffers
and events, ending 22:12:02-03), last line "trace-admin ended: exit 5
(interrupted, for example by Ctrl+C)", `$LASTEXITCODE` 5, and the window
stayed open. `logman query -ets` afterwards: neither session (it listed
a session `UQI_local_trace` not seen before; not ours, which have fixed
names, and left alone). The parts were deleted.

**An empty run, cause unknown** (during test-4, about 14:34): in the
second elevated window, the owner's first `trace-admin.ps1 -Tag test-4
-Seconds 60` returned to the prompt with no output at all; the second,
the same command, printed the lock refusal. The owner did not press
Ctrl+C. The script had no path that ends without printing a line: a
refusal wrote "REFUSED: …" to stderr and exited 3, an unexpected error
printed PowerShell's error. Without administrator rights it did not
reproduce: 40 runs in pairs at offsets from 0 to 3 s, with the same tag,
each printed its REFUSED line and exited 3; a second process opening the
lock file while another created and deleted it 24,851 times got only
sharing violations (IOException 0x80070020, which the script catches),
never access denied. The cause stays open. Since then every run ends with
a last stdout line `trace-admin ended: exit N (outcome)`, written in a
finally block around the whole main part: refused, checks only, merged,
not merged, error (an unexpected error's message goes to stderr first,
exit 1), or "without an outcome" after an interruption (since test-8
"exit 5 (interrupted, …)", above). Only a killed
process or a closed window ends without it. A run that again prints
nothing is then one that never reached the script. The interruption path
was tested with a real Ctrl+C in test-8 and test-9, above, and by test 41
of `trace-admin.tests.ps1` without administrator rights.

**Test 41 fails since 2026-12-10, cause unknown.** On 2026-12-10, about
08:00, test 41 failed in the working tree:
`FAIL 41. real Ctrl+C: interrupted before the wait ended  exit , 26,9 s`
and `FAIL 41. real Ctrl+C: last line names the interruption, exit 5  exit ;
last 'test wait: 30 s'; stderr ` (empty), while its harness check passed
(`41. harness: child reached the wait and Ctrl+C was sent`): the Ctrl+C
was sent and the child, waiting 30 s, had not ended at the test's 28 s
limit. As a control, the committed script and tests (HEAD `14b481a`), in
a separate folder, failed the same two checks the same way (26.7 s). On
2026-12-08 and 2026-12-09 the test passed; pwsh is the same 7.7.0
(installed 2026-11-18). The failure is therefore not caused by the
`-CpuSamples` change made that day; what changed on the machine is not
known. The test was not rerun to get a pass. Until it is explained, exit
5 on interruption rests on the owner's elevated test-9 of 2026-12-08, not
on a passing harness test.

### Elevated tests ended 2026-12-08

The owner ended the elevated test
sequence after test-9: the script serves a handful of traced runs, and
the two remaining cases are rare on this machine and already have printed
manual steps. Tested elevated: the start, ownership check, stop and merge
(test-2, test-3), the lock against a second run (test-4), a session that
ends early (test-5), the size stop (test-6 found the margin too small,
test-7 merged after the fix) and Ctrl+C (test-8, test-9). Not tested:

- **A closed window mid-run.** The sessions are expected to keep running
  and the script prints no last line. In an elevated shell, run
  `logman query "NT Kernel Logger" -ets` and `logman query crossings-gpu
  -ets`; only for a session whose `Output Location` is exactly this run's
  part file, stop it right after that check with `xperf -stop` (kernel
  logger) or `xperf -stop crossings-gpu`, then delete the part files and
  the ready file. Check 5 of a later run names such leftovers in the same
  way and gives the stop command only for this script's part files.
- **A start that collides with a kernel logger already running (A2).**
  Check 5 refuses while a session named `NT Kernel Logger` runs, so this
  needs one started between check 5 and the script's own start. Nothing
  on this machine starts one; if a run's kernel start fails, the script
  attempts no stop of a session it has not confirmed as its own.

## Idle baseline and whole-build traces, 2026-12-09

Four runs under the corrected plan, with the orchestration session's
"host quiet" (no lane building or measuring), the owner at an elevated
shell, the Discord reader closed; the Discord app, ChatGPT, Chrome and 13
`claude` processes stayed open. Predictions were written before the runs
(the session's run sheet) and are kept as written; misses are stated as
misses. Every run: stop by time, merged, 0 lost events and 0 lost buffers
(`xperf -a tracestats`), nothing of this script left running afterwards
(`logman query -ets`). Aggregates: [idle](results/2026-12-09-idle-baseline.txt),
[builds](results/2026-12-09-build-traces.txt).

**xperf's dump step returned 262403 on every trace** (here and on the
2026-12-08 test traces), after warnings that one classic event class
(`{b3e675d7-…}`, 42 events in each build) is invalid, then "invalid data
events have been encountered". What the code means is not established, so
the figures are not called clean on that point. Before each build's trace
was deleted, its dump was compared with `tracestats -detail`
(16,416,052 events vs the analyzer's 16,415,439 + 682 malformed rows;
57,922,007 vs 57,921,371 + 570) and its last event was found within
0.12 s of the trace's end. **That is a gross truncation check only, not
proof that every event was kept** (owner's review of 2026-12-09): the
analyzer's two counters overlap (an event with a timestamp can also be
counted malformed, while lines without a timestamp, xperf's messages and
continuation lines, are counted malformed only), the sums are off by
+69 and −66 rows, and a last timestamp near the end cannot show events
missing in the middle. Exact completeness of these two dumps stays
unresolved; the traces are deleted. The next trace whose dump warns is
checked per priced event class, and kept until that check passes
([Command](#command)).

| Run | Conditions | Predicted | Measured |
| --- | --- | --- | --- |
| `idle-2`, 120 s | 383–391 processes, 13.9–14.2 GB free, owner hands off | 250–600 MB; file requests < 1,355/s, QueuePacket < 374/s, switches < 6,650/s | 178 MB (miss); 945 / 39 / 5,106 per s; machine CPU 41.7 s in 124 s (0.34 core) |
| `idle-sys-2`, 60 s, system calls | same | 0.3–1.3 GB; 30,000–150,000 calls/s | 204 MB (miss); 29,222 calls/s (just below: miss, quiet side) |
| `build-2` (B1 again), 180 s | 393 processes, 14.6 GB free | 90–110 s; 1.5–2.4 GB; 525–545 processes; 3.7–4.9 M file events | 94 s; 1,260 MB (miss); 538; 4,302,239 (B1: 4,307,734) |
| `build-sys-2` (B2 again), 150 s, system calls | 396 processes, 13.4 GB free | 90–115 s; kernel part 3.5–6.5 GB; 15–22 M tree calls | 88 s (miss); about 2.0 GB (miss); **13,443,154** (miss, above the 12.94 M refutation line) |

Both builds are whole-build traces: cargo's root started 4.6 and 3.9 s
into the trace and ended 99.7 and 92.7 s in. The idle pair gives the
baseline the research question asked for, for this machine in this state,
at the trace level; the counter part ran later as `idle-ctr-1` (below the table). Idle against
build, each ratio with its scope and window:

| Rate, whole machine | Idle | Build | Ratio | Build window |
| --- | --- | --- | --- | --- |
| System calls, trace | 29,222/s (`idle-sys-2`, 60 s) | 135,191/s (`build-sys-2`) | 4.6 | the whole 153.3 s trace, including about 60 s after the root ended |
| System calls, counter | 89,711/s (`idle-ctr-1`, 60 s, 16:53) | 198,613/s (`build-sys-2`'s sampler) | 2.2 (6.8 against the idle trace, mixing instruments) | the sampler's 90.6 s around the build |
| File requests, trace | 945/s (`idle-2`, 124 s) | 15,999/s (`build-2`) | 16.9 | the whole 182.7 s trace, including about 83 s after the root ended |

The trace ratios are full-trace averages and understate the rate during
compilation. The counter ratio, 2.2×, uses the same instrument in both
runs; only the earlier 6.8× (build counter against the idle trace) mixed
counter and trace.

**Idle counters (`idle-ctr-1`, 2026-12-09 16:53, 60 s, sampler only, reader
closed, host quiet).** The counter reads 89,711 system calls/s and 21,590
context switches/s on the idle machine, 3.1 and 4.2 times what the idle
traces saw (29,222/s and 5,106/s). The sampler ran during this run and
used 23.8 % of a core; the traces ran without it. Whether the gap is the
sampler's own load, a difference in what the two instruments count, or a
different moment of the day is not separated: unexplained. This run was
also **not hands-off**: the owner was typing to the orchestration session
and that session ran process lists inside the window, while the morning
idle traces were hands-off. So the idle comparison mixes instrument,
time of day and user activity.

Two more idle counter runs followed at 16:57–16:59 (`idle-ctr-2` at a
1000 ms interval, `idle-ctr-3` at 10000 ms, prediction written first,
again not hands-off): 127,765 and 78,280 calls/s. The slower run cut the
sampler's own CPU from 24.7 % to 5.0 % of a core but still read
78,280/s, which meets the refutation threshold written beforehand
(at or above 75,000/s). That threshold result does not settle the
sampler's contribution to the gap: each run had uncontrolled background
activity, and the sampler's CPU time measures time, not the system calls
it induced. The sampler's share stays unresolved; a causal estimate
would need repeated, interleaved runs under comparable host activity.
The first prediction missed (127,765/s against 75,000–105,000/s). The
two 1000 ms runs differ by 38,054/s, the 1000-to-10000 ms change was
49,485/s; with one run per setting these do not show which effect is
larger.

During `build-sys-2` the counter read 198,613/s against the trace's
135,191/s, but **over different windows**: the counter over its 90.62 s
around the build, the trace over all 153.28 s, including about 60 s
after the build root ended. The saved aggregates hold no machine-wide
trace count for the build window (the trace is deleted), so the two
cannot be put on one window now. If the 60 s after the build ran near
the idle trace's 29,222/s, the trace's machine-wide rate inside the
build was about 200,000/s, close to the counter; that is arithmetic on
an assumed tail rate, not a measurement. So the earlier "similar gap
during the build" may be a window artefact and is withdrawn as an
observation.

**Same minute (`same-1`, 17:50, sampler and `-Syscalls` trace together,
owner hands off, prediction written first).** The trace saw 69,561
calls/s for the whole machine, the counter 55,555/s over its 52.3 s
inside the trace. 0.80× is the ratio of these two published averages,
which cover different windows (63.92 s and 52.33 s); it is "in
between" by the conditions written beforehand. The saved totals do not
fix the order during the overlap: the two would be equal there if the
trace recorded its remaining 1,539,048 calls in the outer 11.59 s
(about 132,791/s, which includes the start and end rundowns), and a
higher outer rate would put the trace *below* the counter during the
overlap. So the run does **not** show that the trace missed no calls.
What it does show, by arithmetic: the counter's own 55,555/s rules out
an undercount by the trace of 60,000/s in that window; a smaller
undercount remains possible. Why the counter read three times the
morning idle trace earlier is unexplained. The trace's 69,561/s also
missed its predicted 25,000–60,000/s. Dump check, limited to what was
recorded: the system-call entries equal xperf's count exactly
(4,446,006); context switches and three file classes agree to within
the one type-definition line; GPU classes, the other file classes and
the endpoint timestamps were not compared, so the broader completeness
check of the procedure is unverified. A repeat saves the trace's entry
count between the two counter snapshots, with their timestamps, before
the trace is deleted. Counter and trace system-call
rates are still not compared across runs; the counter ratio above is the
like-for-like one ([idle results](results/2026-12-09-idle-baseline.txt),
[same-minute results](results/2026-12-09-same-window.txt)).

**Same window (`same-2`, 2026-12-10 07:11, the repeat).** Same setup as
`same-1` on an idle machine, scripts unchanged; the analysis counted the
trace's system-call entries over the counter's 51.39 s. The window is
aligned to the recorded snapshot starts: the sampler takes each
snapshot's wall-clock time just before it reads the System counters, so
the delay until the counters were actually read is not measured. That
time was mapped into trace time through the placeholder's process start
and, separately, through the trace's own start time; the two mappings
agree to 43 µs, which checks the conversion only. As a sensitivity check,
moving either boundary by 10 ms changes the trace count by 0.06 %. Two
ratios for this run: counter over the trace's whole-span average,
55,291 / 71,499 = **0.773**; counter over the trace's count in the same
window, 2,841,439 / 2,854,756 = **0.995**, which by the condition written
beforehand (0.90–1.10) means the two instruments agree on system calls,
in this idle minute. Context switches were not compared (different
windows and definitions; the dump was deleted before a windowed count).
Outside the window the trace recorded about 138,000 calls/s in the two
outer intervals combined; which activities made them would need a
breakdown that was not saved (the placeholder started 237 ms *inside*
the window, so it is not among them). Unequal windows are therefore a
plausible explanation for `same-1`'s 0.80×, not a shown one: neither
`same-1` nor the build with system calls (`build-sys-2`) has a trace
count over its counter window, and both traces are deleted. The
build-specific question stays open, and with it the sensitivity case of
5.75 M extra calls attributed to the build's process tree. Completeness
check before deletion: 0 lost events; system calls, context switches,
every priced file class and the DxgKrnl queue, present and signal classes
equal xperf's own counts exactly; the separate count of dump lines
without a timestamp, which the deletion procedure requires after a
262403 return, was not recorded, so that part of the check is
unverified for this run; xperf's 262403 return remains unexplained
([results](results/2026-12-10-same-window-2.txt)).

**The failed scaling assumption.** The prediction of 15–22 M system calls
assumed the build's untraced last 39 % on 2026-12-08 made calls at about
the rate of its first 61 %. The whole build made 13.44 M, only 0.5 M more
than the 12.94 M counted in the first 57.4 s then: nearly all of the
build's system calls fall early, or the two builds differ (one run each).
No published figure scaled 12.94 M by the traced share, but the
**17.46 M provisional sum** rested on the same kind of assumption: it
added the whole machine's 36.3 s tail as if the build's calls continued.
It is withdrawn, and with it every figure built on it in the
[traced-build tables](#traced-builds-2026-12-08): the upper ends 1.27 %
(saving, additive), 1.13 % (replacement), 1.09 % and 0.97 % (mitigation
cost), and the ranges 0.84–1.27 % and 0.76–1.13 % quoted in the
[isolation note](../../research/isolation/application.md) and the
[handoff](../../handoff.md). The 12.94 M rows stand as what they were, a
partial count.

**Two CPU denominators, 23 % apart.** The trace's scheduled CPU of the
tree (each thread's switch-in to its switch-out) is 725.7 s and 729.6 s;
the sampler's tree CPU is 592.5 s and 588.2 s. The trace saw 538
processes, the sampler 316: it misses processes shorter than its 1 s
interval, which pushes its figure down. On that ground the trace figure is
the more complete one. Whether the missed processes account for the whole
gap of about 137 s was not checked (the per-process data is deleted), so
the size of the gap is recorded as unexplained, and both are shown.

**The two denominators also cover different windows** (owner's review of
2026-12-09). In `build-sys-2` the root ended 92.68 s into the trace, but
only 537 of the tree's 538 processes have a recorded end, so the
analyzer counts the tree's calls, file events and scheduled CPU up to
the last event, 153.28 s: 60.60 s in which a descendant could still
have worked after the root ended (`build-2`: 83.06 s). The sampler's CPU
covers 90.62 s around the build. So the sampler column divides counts
from the longer window by CPU from the shorter one, and the trace column
uses one window for both but may include work after the build. The saved
aggregates do not show whether any tree work fell after the root's end,
so this may also be part of the CPU gap. The percentages below stand as
computed and carry this qualification; a repeat saves the counts and
CPU within the root's lifetime and after it separately (Planned runs).

**Priced from one build.** For the first time system calls and file
events come from the same build (`build-sys-2`), its whole run, with the
same prices and rules as above (saving: 189.1 − 1.1 ns per call, 984.5 −
1.1 ns per round trip; mitigation cost: 189.1 − 20.5 and 984.5 − 160.5
ns; additive and replacement rules as defined above). As a share of the
tree's CPU, trace denominator 729.6 s / sampler denominator 588.2 s:

| File events priced | Kernel still walled: saving | In the kernel's space: saving, additive | … replacement | Mitigation cost, additive | … replacement |
| --- | --- | --- | --- | --- | --- |
| all 4,289,119 | 0.58 / 0.72 % | 0.92 / 1.15 % | 0.81 / 1.01 % | 0.80 / 0.99 % | 0.70 / 0.86 % |
| without `Close`: 3,440,628 | 0.46 / 0.58 % | 0.81 / 1.00 % | 0.72 / 0.89 % | 0.70 / 0.87 % | 0.62 / 0.77 % |
| without `Cleanup` and `Close`: 2,583,455 | 0.35 / 0.43 % | 0.69 / 0.86 % | 0.63 / 0.78 % | 0.60 / 0.75 % | 0.54 / 0.67 % |

`build-2`'s file rows give the same walled-kernel savings to within 0.01
point. **Reading:** with the kernel still walled the saving is 0.35–0.72 %,
below the 1 % yardstick under every row and denominator. In the kernel's
space it is 0.63–1.15 %: with the trace's denominator 0.63–0.92 %, all
below the yardstick; with the sampler's 0.78–1.15 %, on either side of
it: at or above 1 % only where every file event counts as a round trip
(1.15 % additive, 1.01 % replacement) or every one but `Close` under the
additive rule (1.00 %). The mitigation cost is 0.54–0.99 %. All of this
still rests on the unvalidated mapping of Windows events to crossings,
on counts and CPU taken over the windows described above, and on one
build of one project.

**The system-call count itself is in doubt, in one direction** (added
2026-12-09 after `idle-ctr-1`). Every system-call figure in the table
above is the trace's count. The performance counter reads more: about
60,000 calls/s more for the whole machine on the idle machine (+60,489/s)
and a similar amount during `build-sys-2` (+63,422/s). Which instrument
is right is unexplained (idle counters paragraph above). If the counter
is right, the trace misses calls, and the tree's 13.44 M could be low;
the walled-kernel column prices no system calls and is not affected.

*Qualified the same evening:* the build-time +63,422/s compares the
counter over 90.62 s with the trace over 153.28 s, which includes about
60 s after the build; on the same window the two may agree (idle counters
paragraph above). **The what-if below may therefore rest on a window
artefact, not a real gap**; it is kept as recorded. *Then* `same-1`:
the counter's average was 20 % below the trace's over overlapping but
unequal windows; that rules out a 60,000/s undercount in that minute but
not a smaller one (same-minute paragraph). The table below is a
sensitivity case, not a bound; the measured figures above stand as the
result.

*Sensitivity case, not a finding and not a bound:* if the tree had made
5.75 M more system calls (the build-time rate difference, 63,422/s, ×
the sampler's 90.62 s; that product assigns the trace's full-run
average to the sampler's window, and the trace's count inside that
window is not known, so it is an assumption, not a worst case), × 188.0
ns = 1.08 s more saving, the kernel's-space saving becomes:

| File events priced | Additive, as measured | Additive, what-if | Replacement, as measured | Replacement, what-if |
| --- | --- | --- | --- | --- |
| all | 0.92 / 1.15 % | 1.07 / 1.33 % | 0.81 / 1.01 % | 0.96 / 1.19 % |
| without `Close` | 0.81 / 1.00 % | 0.96 / 1.19 % | 0.72 / 0.89 % | 0.87 / 1.08 % |
| without `Cleanup` and `Close` | 0.69 / 0.86 % | 0.84 / 1.05 % | 0.63 / 0.78 % | 0.78 / 0.96 % |

(trace denominator / sampler denominator, as above.) The range would move
from 0.63–1.15 % to 0.78–1.33 %; with the trace's denominator from
0.63–0.92 % to 0.78–1.07 %. Three estimates would newly cross the 1 %
yardstick: one with the trace's denominator (all file events, additive,
0.92 → 1.07 %) and two with the sampler's (without `Close`,
replacement, 0.89 → 1.08 %; without `Cleanup` and `Close`, additive,
0.86 → 1.05 %). The mitigation cost would rise by 0.13 (trace
denominator) or 0.16 (sampler denominator) points. This answers "what
if the tree made 5.75 M more calls"; it does not replace any figure
above.

**Tracing's cost**, as before not separable: the traced builds took 94
and 88 s (cargo), the untraced ones of 2026-12-07 89–94 s.

## File-event calibration (prepared 2026-12-11, not run)

Option A of 2026-12-11, step 1, chosen by the owner through the
orchestration session. **Question:** how many `FileIo` events of each
kind, and how many system calls, does the kernel trace record per known
file call? Every priced build row counts `FileIo` events as requests
(`FILE_REQUESTS` in `etw.rs`), with `Cleanup` and `Close` apart, and
offers three rows (all events, without `Close`, without `Cleanup` and
`Close`) because which of them is a separate call was unknown.

**Program:** [`file-calib.rs`](file-calib.rs), a single-file `rustc`
build. `file-calib drive DIR N` prepares a scratch folder, copies itself
to `DIR\bin\fc-<phase>.exe` once per phase and runs each copy in turn, so
`crossings etw DUMP --root-name fc-<phase>.exe` counts each phase on its
own with the existing analyzer. Phase `none` (first) and `none2` (last)
make no file call: the start-and-exit baseline the others subtract, and
a check that it stays constant. Untraced dry run on 2026-12-11 with
N = 10,000 (free memory 11,315 MB): all ten phases about 5.5 s, of which
`create-delete` 4.0 s, `dirlist` 0.6 s, `open-close` and `stat` 0.35 s
each, the rest under 0.1 s; `flush` makes N/50 = 200 calls.

**Predictions, written before any traced run** (per call, after
subtracting the mean of `none` and `none2`; kinds not named: 0):

| Phase | Call | `FileIo` per call | System calls per call |
| --- | --- | --- | --- |
| `open-close` | `CreateFileW`, `CloseHandle` | Create 1, Cleanup 1, Close 1 | 2 |
| `dup-close` | `DuplicateHandle`, `CloseHandle` (not the last handle) | none | 2 |
| `read` | `ReadFile` 4 KiB at offset 0, cached | Read 1 | 1 |
| `write` | `WriteFile` 4 KiB at offset 0, no flush | Write 1 | 1 |
| `stat` | `std::fs::metadata` | Create 1, QueryInfo 1–4, Cleanup 1, Close 1 | 3–7 |
| `dirlist` | `std::fs::read_dir` to the end, 10 entries | Create 1, DirEnum 1–3, Cleanup 1, Close 1 | 3–6 |
| `flush` | `WriteFile` + `FlushFileBuffers` | Write 1, Flush 1 | 2 |
| `create-delete` | create, write 1 byte, close, `remove_file` | Create 2, Write 1, one of Delete/SetInfo 1, QueryInfo 0–2, Cleanup 2, Close 2 | 5–9 |

**What would refute them, and what follows:**
1. *Cleanup and Close.* If `open-close` gives Cleanup 1.00 ± 0.02 and
   Close 1.00 ± 0.02 per call, one `CloseHandle` produces both events:
   pricing them as two round trips counts one call twice, and the build
   tables' "without `Cleanup` and `Close`" row is the one that prices
   each call once. If Close is well below 1 in the caller's process
   (for example charged to System when the file object is freed later),
   that is recorded per phase, and the "without `Close`" row is the
   closer one.

   *Correction of 2026-12-13, made after the `fcal-1` result was seen;
   the rule above is kept as committed.* `fcal-1` showed what the rule
   tests: one `CloseHandle` on a file's last handle gives one Cleanup and
   one Close (`open-close`: 1.00 and 1.00 per call; results below). The
   rule then names the wrong row. "Without `Cleanup` and `Close`" prices
   no close at all, so it counts each open once and each close zero
   times. "Without `Close`" counts each open once (Create) and each
   close of a file's last handle once (Cleanup). From now on it is the
   row used to price each such call once. Its unit is one Cleanup per
   last-handle close. Closing a handle that is not the last makes no
   file event (`dup-close`: 10,000 duplicate handles closed while the
   original stayed open, one Cleanup above the baseline). So the row
   does not price every handle close, and this run does not show one
   event per arbitrary application call. The owner chose this correction on
   2026-12-13 (answer "A", relayed by the orchestration session). It
   covers this note only. The build rows already computed are unchanged,
   and re-pricing them waits for the owner's agreement, with the old and
   new figures side by side.
2. *Cached reads and writes.* Read and Write each 1.00 ± 0.02 per call.
   If either is near 0, cached reads or writes are not traced as `FileIo`
   events, and the build's file counts are lower bounds for that kind.
3. *Handle duplication.* `dup-close` at most 0.02 `FileIo` events per
   call. If it is 1 or more, closing a non-last handle counts as a file
   event, and the build's file rows overcount.
4. *The other phases.* Each kind in its predicted range. A kind outside
   it, or a kind not in the table, revises `FILE_REQUESTS` to the
   measured kinds; the build rows are then re-priced from the saved
   aggregates (analysis only, no new run).
5. *System calls.* Outside the predicted range is recorded and does not
   change the file-event mapping; it is the measured basis for "each
   file round trip replacing one system call" in the replacement rule.

**Validity conditions, also fixed beforehand:** 0 lost events and
buffers; the completeness check of the Command section for system calls
and file events; `none` and `none2` within 50 events of each other per
kind (otherwise the baseline is unstable: recorded, and one repeat
proposed); every phase's stdout line present with its call count. The
tolerance ± 0.02 per call is ± 200 events at N = 10,000, about ten times
any start-and-exit difference expected between two copies of one
program.

**Run sheet (needs the orchestration session's go, a quiet host and the
Discord reader closed).** Window 1, normal shell, in this folder; it
waits for the trace before it starts the program:

```powershell
$B = "$env:TEMP\crossings-build"; $D = "$env:TEMP\file-calib\fcal-1"
rustc -O --edition 2021 file-calib.rs -o $B\file-calib.exe
$f = pwsh -NoProfile -File sample-counters.ps1 -Tag fcal-1 -WaitForTag fcal-1 `
    -WorkloadExe $B\file-calib.exe "-WorkloadArgs:drive $D 10000" | Select-Object -Last 1
$sampleOk = $LASTEXITCODE -eq 0 -and $f
```

Window 2, the owner's elevated shell, in this folder, started after
window 1 is waiting:

```powershell
pwsh -NoProfile -File trace-admin.ps1 -Tag fcal-1 -Seconds 30 -Syscalls -CheckOnly
pwsh -NoProfile -File trace-admin.ps1 -Tag fcal-1 -Seconds 30 -Syscalls
```

Then, in window 1, no administrator rights: `tracestats`, the dump and
the completeness check exactly as in the Command section with
`$t = "$env:TEMP\crossing-rates\fcal-1"`, and per phase:

```powershell
foreach ($p in 'none','open-close','dup-close','read','write','stat','dirlist','flush','create-delete','none2') {
    "== $p"; & $B\crossings.exe etw "$t.csv" --root-name "fc-$p.exe" }
& $B\file-calib.exe clean $D
```

Only the per-phase counts by event kind, the stdout lines and the loss
record go to `results/`; the trace, dump and sampler files are deleted by
the guarded lines of the Command section.

### Result, `fcal-1`, 2026-12-12

The run sheet above ran on 2026-12-12 at 12:03 with the orchestration
session's go. The owner ran the two elevated commands. Window 1 changed
one thing: the sampler waited up to 1,500 s for the trace
(`-WaitTimeoutSeconds 1500`) instead of the default 300 s. That affects
only the waiting time.
[Aggregates](results/2026-12-12-file-calibration.txt)

**The run.**
- **Trace:** `-CheckOnly` passed. The trace ran 30.1 s from confirmation
  to stop, stop reason time, and `trace-admin.ps1` ended with
  `exit 0 (merged)`. tracestats spans 33.4 s, sessions' starts and stops
  included.
- **Program:** `file-calib` ran 5.7 s inside the trace and exited with 0.
  All ten stdout lines are present with their call counts.
- **Host before the run:** 15,423 MB free memory and 391 processes, with
  Chrome, the Discord app and six idle codex processes open, and the
  Discord reader closed. The machine was not idle: 116,000 system calls
  per second machine-wide.

**Validity: every condition written beforehand was met.**
- 0 lost events and 0 lost buffers.
- The dump returned 262403. The completeness check passed: every priced
  class has xperf's count in timestamped dump rows. The 1,754 lines
  without a timestamp were counted apart, and the first and last
  timestamps fall inside the trace.
- `none` and `none2` have identical file-event counts, and their system
  calls differ by 1 (742 and 741).
- A recount straight from the dump, within each process's lifetime,
  equals the analyzer's counts for every phase and kind.

**File events per call, baseline subtracted, against the predictions:**

| Phase | Measured | Verdict |
| --- | --- | --- |
| `open-close` | Create 1.00, Cleanup 1.00, Close 1.00 | as predicted |
| `dup-close` | 3 events in 10,000 calls | as predicted |
| `read` | Read 1.00 | as predicted |
| `write` | Write 1.00 | as predicted |
| `stat` | Create 1.00, QueryInfo 1.00, Cleanup 1.00, Close 1.00 | as predicted |
| `dirlist` | Create 1.00, DirEnum 3.00, Cleanup 1.00, Close 1.00 | as predicted |
| `flush` | Write 3.01 (predicted 1), Flush 1.00 | refuted |
| `create-delete` | Create 2.00, Write 1.00, Delete 1.00, Cleanup 2.00; QueryInfo 3.00 (predicted 0–2), Close 1.00 (predicted 2), FSCTL 1.00 and Read 0.08 (not predicted) | refuted |

**What the unexpected events are.**
- **`flush`:** of its 607 writes, 202 are ordinary and 405 carry the
  paging-I/O flag. Up to the Cleanup of `data.bin` that ends the loop
  there are 200 ordinary writes to `data.bin`, the program's own, and
  402 paging writes: 200 to `data.bin` and 202 to `$LogFile`. These
  are the excess the flushes bring, charged to the calling process.
  After that Cleanup come 2 ordinary writes to the program's output
  file and 3 paging writes (one each to that file, `$Mft` and
  `$LogFile`). They are like the baselines' writes, five in each of
  `none` and `none2`. The call itself gives one Write. The
  whole-phase count is 405 paging writes, of which 402 are the loop's
  excess.
- **`create-delete`:**
  - Observed: its 785 reads all carry the paging-I/O flag, on
    `$UsnJrnl`.
  - Per cycle, two `FileNetworkOpenInformation` queries and one
    `READ_FILE_USN_DATA` arrive under other request packets than the
    program's open and cleanup. Other packets suggest another issuer
    but do not identify it. That these come from the kernel and not
    from the program is an inference, not shown.
  - Of the 20,000 files it opened, 10,000 are closed in the program,
    4,450 in System within the trace, and 5,550 not before the trace
    ends.

**System calls per call**, against the predictions (no symbols, so the
extra calls are counted but not named):

| Phase | Measured | Predicted |
| --- | --- | --- |
| `open-close` | 5 | 2 |
| `dup-close` | 2 | 2 |
| `read` | 1 | 1 |
| `write` | 1 | 1 |
| `stat` | 7 | 3–7 |
| `dirlist` | 8 | 3–6 |
| `flush` | 2.05 | 2 |
| `create-delete` | 29 | 5–9 |

Three phases clearly miss their prediction: `open-close`, `dirlist`
and `create-delete`. `flush` lies slightly above it,
(1,152 − 741.5) / 200 = 2.05, about 10 calls in 200. That case is left
unclassified, because no tolerance was set for a phase of 200 calls.
The baselines' file events are identical; their system calls are 742
and 741. By rule 5, values outside the predicted range are recorded and
do not change the file-event mapping.

**What follows, by the rules written beforehand:**
1. **Rule 1 holds:** closing a file's last handle produces both a
   Cleanup and a Close. The dated note under rule 1 corrects which row
   prices each such close once: "without `Close`". Its unit is one
   Cleanup per last-handle close.
2. **Rules 2 and 3 hold:** cached reads and writes are traced, one event
   per call, and closing a handle that is not the last one makes no file
   event.
3. **Rule 4 applies:** `flush` and `create-delete` show kinds outside
   their ranges.
   - **What this suggests for the builds:** their file counts may
     include events that are not the program's calls. The paging flags
     on the flush writes and the journal reads are observed. That the
     extra queries come from the kernel is inferred.
   - **Why the saved build counts cannot be corrected from this:** each
     kind is one total. `Write`, for example, adds ordinary and paging
     writes together. Removing a kind from `FILE_REQUESTS` would drop
     genuine calls too, such as the ordinary writes that `write`
     measured at one per call.
   - **What a correction needs:** a re-pricing from kind totals alone is
     a sensitivity estimate. A measured correction needs build counts
     split by the relevant flags, or other evidence of where the events
     come from.

   Revising `FILE_REQUESTS` and re-pricing the build rows both wait for
   the owner's agreement, with the old and new figures side by side.

**Files.** The trace, its dump and the sampler's files are kept under
`%TEMP%` for the owner's review, against the run sheet's guarded delete.
The program's scratch folder was deleted after the run.

## GPU calibration (prepared 2026-12-13, not run)

Option A of 2026-12-11, step 2. The owner said on 2026-12-13 to continue
with the next phase. **Question:** how many DxgKrnl events of each kind,
and how many system calls, does the kernel trace record per known Vulkan
call? The crossing-rate pricing counts these DxgKrnl kinds per process as
round trips: `QueuePacket/win:Start`, `Present/win:Info` and
`VidSchiSignalSynchronizationObjectFromCpu/win:Info`. Meridian's planned
per-frame figures divide by `Present/win:Info`. None of these mappings has
been checked against a known call sequence.

**Program:** [`gpu-calib/gpu-calib.cpp`](gpu-calib/gpu-calib.cpp), built
with CMake, MSVC and the Vulkan SDK. It has no shader; the clear is
`vkCmdClearColorImage`.
- **How it runs:** `gpu-calib drive DIR F` copies itself to
  `DIR\bin\gc-<phase>.exe` once per phase and runs each copy in turn. So
  `crossings etw DUMP --root-name gc-<phase>.exe --dxg-kinds` counts each
  phase on its own.
- **Analyzer option:** `--dxg-kinds` was added on 2026-12-13 for this. It
  lists every DxgKrnl kind in the tree with the machine's count beside it.
  A test failed before the change, and on the kept `fcal-1` dump the
  existing rows and the malformed-row count are unchanged.
- **Each phase:** opens a 640 × 360 window on the RTX 3070 Ti
  (`10de:2482`) and uses a FIFO swapchain with one frame in flight. Each
  frame ends with one `vkWaitForFences`.
- **The phases:**
  - `init` (first) and `init2` (last) set everything up and tear it down
    without a frame. They are the baseline the others subtract.
  - `p1`: acquire, one `vkQueueSubmit` (the clear), present.
  - `p4` and `p16`: as `p1` plus 3 or 15 extra `vkQueueSubmit` calls, each
    of one command buffer holding one barrier.
  - `batch4`: as `p1`, but those 3 command buffers and the clear go in one
    `vkQueueSubmit`.
  - `sig4`: as `p1` plus 4 host signals of a timeline semaphore
    (`vkSignalSemaphore`) per frame.
  - `nopresent`: one `vkQueueSubmit` and a fence wait, without acquire or
    present.
- **Output:** each phase prints its frames, submits, command buffers,
  presents, signals, fence waits, present mode and swapchain images.
- **F = 600:** about 10 s per present phase at the display's 59 Hz.

**State recorded before writing this:**
- **GPU and driver:** RTX 3070 Ti, NVIDIA 621.47 (Vulkan 1.4.357),
  Vulkan SDK 1.4.328.1. The display runs 3840 × 2160 at 59 Hz.
- **Hardware GPU scheduling:** the registry has no `HwSchMode` value,
  which leaves the driver's default. The `fcal-1` dump contains
  `QueuePacket` and `DmaPacket` events, which suggests software scheduling
  (an inference). The run records the state from `dxdiag` before the
  trace.
- **Checked 2026-12-19 14:10, before any trace:** `dxdiag` reports
  `Hardware Scheduling: DriverSupportState:Stable Enabled:True` for the
  RTX 3070 Ti, driver 32.0.16.2147 (NVIDIA 621.47). `HwSchMode` is still
  absent, so the driver's default is hardware scheduling. Unless the
  state changed between 2026-12-12 and today, which nothing records, the
  inference above is wrong: `QueuePacket` and `DmaPacket` events also
  appear with hardware scheduling on. The predictions are unchanged.
  `dxdiag` also lists a second display, 1080 × 1920 at 165 Hz, beside
  the 3840 × 2160 one at 60 Hz. FIFO paces to the display that holds the
  window. The per-frame predictions do not depend on the rate. The
  run records which display held the window.

**Predictions, written before any build or run.** Per frame, after
subtracting the mean of `init` and `init2` and dividing by F. Write
p(k) for the per-frame count of kind k in phase p.

| Quantity | Predicted |
| --- | --- |
| `Present/win:Info` per frame, in `p1`, `p4`, `p16`, `batch4` and `sig4` | 1 (0.98–1.02) |
| `Present/win:Info` per frame in `nopresent` | 0 (at most 0.02) |
| `QueuePacket/win:Start` per extra submit, s = (p16 − p4) / 12 | 1 (0.95–1.05) |
| (p4 − p1) / 3 for the same kind | within 0.1 of s |
| `QueuePacket/win:Start`, batch4 − p1 | 0 (within ±0.1) |
| `QueuePacket/win:Start` per frame in `p1` | 1–6 |
| `QueuePacket/win:Start` per iteration in `nopresent` | 1–3 |
| CPU signal events per host signal, (sig4 − p1) / 4 | 1 (0.9–1.1) |
| `WaitForSynchronizationObjectFromCpu/win:Info` per frame, `p1` | 0–1 |
| System calls per frame, `p1` | 5–60 |
| System calls per extra submit, (p16 − p4) / 12 | 1–5 |
| System calls, batch4 − p1 | 0–1 |
| System calls per host signal, (sig4 − p1) / 4 | 0–2 |

**What would refute them, and what follows:**
1. **Frames.** Present must be 1.00 ± 0.02 per frame in every present
   phase and at most 0.02 in `nopresent`.
   - *If it holds:* `Present/win:Info` counts `vkQueuePresentKHR` calls
     for a FIFO Vulkan swapchain in a window on this driver. Meridian's
     per-frame figures may then divide by it, once Meridian's present
     mode is recorded.
   - *If it does not:* the kind that is 1.00 per present is named
     instead (from `--dxg-kinds`), and the frame metric moves to it
     before Meridian.
2. **Submits.** The test is s within 0.95–1.05 and (p4 − p1) / 3 within
   0.1 of s.
   - *If both hold:* each `vkQueueSubmit` is one kernel submission, and
     the queue row counts submits.
   - *Command buffers or calls:* batch4 − p1 near 0 means one event per
     call; near 3 means one per command buffer. Either way it is
     recorded.
   - *If s is at most 0.05:* submissions do not reach DxgKrnl's queue one
     by one. The `QueuePacket` row then does not count Meridian's
     submits, and it is relabelled.
   - *Any other value:* recorded as measured. Any kind that rises by at
     least 0.5 per extra submit is named as a candidate for the row.
3. **Host signals.** 0.9–1.1 CPU signal events per `vkSignalSemaphore`
   means the CPU-signal row counts host signals. At most 0.1 means host
   signals do not reach the kernel as that event, and the row's meaning
   is revised.
4. **System calls.** Outside a range is recorded and changes no event
   mapping. These are the measured basis for "one frame or one submit is
   n crossings" in Meridian's figures.
5. **What changes in the repository:** a revision of the DxgKrnl rows in
   `etw.rs` follows from 1–3 only on the owner's word. Until then the
   saved aggregates are re-read, and no new run is made.

**Validity conditions, also fixed beforehand:**
- 0 lost events and buffers.
- The completeness check of the Command section passes for system calls,
  `Present`, `QueuePacket` start and CPU-signal events.
- `init` and `init2` are within max(50, 10 %) of each other per kind.
  Otherwise the baseline is unstable: recorded, and one repeat proposed.
- Every phase's stdout line is present, with the planned frames, submits
  and presents, and with `present_mode fifo`.
- The hardware GPU scheduling state is recorded.
- The window stays visible and not minimised. The owner keeps hands off,
  and the Discord reader is closed.

**Run sheet: every step needs the orchestration session's go.**

*Step 0, the build.* A CMake/MSVC build, in a normal shell, in this
folder:

```powershell
$G = "$env:TEMP\gpu-calib-build"
cmake -S gpu-calib -B $G -G "Visual Studio 17 2022" -A x64
cmake --build $G --config Release
```

*Step 1, an untraced dry run.* It opens a window on the desktop:

```powershell
$env:VK_LOADER_LAYERS_DISABLE = '~implicit~'
& $G\Release\gpu-calib.exe drive "$env:TEMP\gpu-calib\dry" 60
& $G\Release\gpu-calib.exe clean "$env:TEMP\gpu-calib\dry"
```

*Dry run, 2026-12-13 08:22, untraced, F = 60.* Build: CMake 4.5.0,
Visual Studio 2022 17.14, Vulkan SDK 1.4.328.1, no compiler warnings.
Every phase printed its planned frames, submits, command buffers,
presents, signals and fence waits, with `present_mode fifo` and 2
swapchain images; exit 0, and `clean` removed the folder. The run took
9.6 s. The present phases took 1.32–1.46 s each and `init`, `init2` and
`nopresent` 0.37–0.59 s, which is about 1 s of frames at the display's
59 Hz plus setup. At F = 600 that predicts about 55 s of program time, so
the 90 s trace leaves room for the sampler's 5 s start delay. Nothing in
the program or the predictions changed.

*Step 2, the trace.* Quiet host, Discord reader closed, owner at the
machine. First record the scheduling state:

```powershell
dxdiag /t "$env:TEMP\gpu-calib\dxdiag.txt"
Select-String -Path "$env:TEMP\gpu-calib\dxdiag.txt" -Pattern 'Hardware Scheduling'
```

Window 1 is a normal shell in this folder. It waits for the trace before
it starts the program:

```powershell
$B = "$env:TEMP\crossings-build"; $D = "$env:TEMP\gpu-calib\gcal-1"
$env:VK_LOADER_LAYERS_DISABLE = '~implicit~'
$f = pwsh -NoProfile -File sample-counters.ps1 -Tag gcal-1 -WaitForTag gcal-1 -WaitTimeoutSeconds 1500 `
    -WorkloadExe $G\Release\gpu-calib.exe "-WorkloadArgs:drive $D 600" | Select-Object -Last 1
$sampleOk = $LASTEXITCODE -eq 0 -and $f
```

Window 2 is the owner's elevated shell in this folder, started after
window 1 is waiting. The size bound at 4,096 MB is 3,328 MB; `fcal-1`
wrote about 12.5 MB/s:

```powershell
pwsh -NoProfile -File trace-admin.ps1 -Tag gcal-1 -Seconds 90 -MaxFileMB 4096 -Syscalls -CheckOnly
pwsh -NoProfile -File trace-admin.ps1 -Tag gcal-1 -Seconds 90 -MaxFileMB 4096 -Syscalls
```

Then, in window 1, without administrator rights: `tracestats`, the dump
and the completeness check, exactly as in the Command section with
`$t = "$env:TEMP\crossing-rates\gcal-1"`. Then per phase:

```powershell
foreach ($p in 'init','p1','p4','p16','batch4','sig4','nopresent','init2') {
    "== $p"; & $B\crossings.exe etw "$t.csv" --root-name "gc-$p.exe" --dxg-kinds }
& $G\Release\gpu-calib.exe clean $D
```

Only these go to `results/`: the per-phase counts by kind, the stdout
lines, the scheduling state and the loss record. The trace, the dump and
the sampler files are deleted by the guarded lines of the Command
section, after the owner's review.

### Result, `gcal-1`, 2026-12-19

The run sheet ran on 2026-12-19 at 22:53, on the owner's word in this
session ("machine is quiet now"). The session started window 1 and the
owner ran the two elevated commands. The build and the dry run were those
of 2026-12-13.
[Aggregates](results/2026-12-19-gpu-calibration.txt)

**The run.**
- **Trace:** `-CheckOnly` passed. The trace ran 90.0 s from
  confirmation to stop, stop reason time, and `trace-admin.ps1` ended
  with `exit 0 (merged)`. The merged file is 1,037 MiB. tracestats spans
  93.8 s, 22:53:55–22:55:29, with the sessions' starts and stops
  included.
- **Program:** 22:54:03 to at most 22:54:58, wholly inside the trace.
  The sampler exited with 0. Each present phase took 10.4 s for 600
  frames, so FIFO paced at about 58 frames/s. That places the window on
  the 60 Hz display (an inference from timing).
- **Host:** 18,557 MB free. No cargo, rustc or reader process was running.
  The Discord app, idle codex processes and browsers were open. The
  machine made 107,000 system calls per second.
- **Hardware GPU scheduling:** on (`dxdiag`, 14:10 the same day).

**Validity.**
- 0 lost events and 0 lost buffers.
- The dump returned 262403. The completeness check passed for every
  priced class, including all three versions of the `QueuePacket` start
  event (148,109). There are 551 lines without a timestamp. The
  timestamps run from 0 to 93.787 s of a 93.83 s trace.
- All eight stdout lines are present with the planned counts and
  `present_mode fifo`.
- **Baseline:** `init` and `init2` agree within max(50, 10 %) on every
  DxgKrnl kind and on system calls (77,505 and 77,277). Context
  switches into the tree do not (1,664 and 894). They are not a
  predicted quantity. On 2026-12-20 the owner accepted the run as valid
  with this difference.
- Whether the window stayed visible and the owner kept hands off is
  not confirmed by the owner. The phases' timings are even (10.37–10.48
  s for each 600-frame phase), which fits an undisturbed window but does
  not show it.

**Against the predictions** (baseline subtracted, per frame of 600):

| Quantity | Measured | Predicted | Verdict |
| --- | --- | --- | --- |
| `Present` per frame, present phases | 0.998 | 0.98–1.02 | holds |
| `Present` per frame, `nopresent` | 0 | ≤ 0.02 | holds |
| `QueuePacket` start per extra submit, s | 0.993 | 0.95–1.05 | holds |
| (p4 − p1) / 3, same kind | 1.007 | within 0.1 of s | holds |
| `QueuePacket` start, batch4 − p1 | 0.042 | 0 ± 0.1 | holds |
| `QueuePacket` start per frame, `p1` | 17.9 | 1–6 | refuted |
| `QueuePacket` start per iteration, `nopresent` | 2.01 | 1–3 | holds |
| CPU signal per host signal | 0.999 | 0.9–1.1 | holds |
| `WaitForSynchronizationObjectFromCpu` per frame, `p1` | 0.02 | 0–1 | holds |
| System calls per frame, `p1` | 60.9 | 5–60 | outside, just above |
| System calls per extra submit | 0.96 (p4 − p1: 1.24) | 1–5 | outside, just below |
| System calls, batch4 − p1 | 0.30 | 0–1 | holds |
| System calls per host signal | 2.27 | 0–2 | outside, above |

**What follows, by the rules written beforehand:**
1. **Rule 1 holds.** `Present/win:Info` counts `vkQueuePresentKHR`
   calls for a FIFO swapchain in a window on this driver, at 599 of 600
   in each phase. Meridian's per-frame figures may divide by it once
   Meridian's present mode is recorded.
2. **Rule 2 holds for submits.** Each `vkQueueSubmit` call gives one
   `QueuePacket` start, whatever the number of command buffers in it.
   - **But a frame is not one packet:** a present adds about 17
     `QueuePacket` starts per frame in the program's own process. In
     each of the five present phases, packets per frame minus submits per
     frame is 16.87–16.97. Measured against `nopresent` it is 15.9,
     because `nopresent`'s one fenced submit makes 2 packets, not 1. A
     present also adds 9 GPU-side signals and 5 GPU-side waits.
   - **What the queue row means:** for Meridian, it counts submits plus
     about 16.9 per present, on this driver with hardware scheduling on.
     Where those packets come from is not identified.
   - **Kinds rising by at least 0.5 per extra submit:** `DmaPacket` Info
     and the CPU-signal kind, each 0.82–1.00. System calls into
     `win32k.sys` rise by 1.00, and DxgKrnl profiler entries by 2.8–3.0.
3. **Rule 3 holds for host signals,** at 0.999 CPU-signal events per
   `vkSignalSemaphore`.
   - **The row counts more than host signals:** it also rises by about
     one for each submit that carries no semaphore (`p4`, `p16`,
     `nopresent`). It does not rise for `p1`'s submit, which waits on and
     signals binary semaphores.
   - **Such a submit is priced twice,** once in the queue row and once
     in the signal row.
   - **Each host signal also brings** one `SignalSynchronizationObjectFromCpu`,
     one `UnwaitCpuWaiter` and one `WaitForSynchronizationObjectFromCpu`.
     It also costs 2.0 system calls into `win32k.sys`.
4. **Rule 4: system calls are recorded.** The measured basis for
   Meridian follows.
   - **Per frame:** a windowed FIFO frame with one submit costs about 61
     system calls, about 33 of them into `win32k.sys`.
   - **Per extra submit:** about one more, into `win32k.sys`.
   - **Per extra command buffer in the same submit:** about 0.1.
   - **What the calibration does not show:** draw calls. Its only
     command is a clear, so the claim that recording commands makes no
     crossing is not tested here.
5. **Rule 5:** the DxgKrnl rows in `etw.rs` change only on the owner's
   word. The owner gave it on 2026-12-20, and no new run is made.

**Analyzer revision, 2026-12-20 (owner's word).**
- **Frames:** the `Present` row is labelled as frames. The per-frame line
  no longer says "not yet validated".
- **Host signals:** the signal row now counts
  `SignalSynchronizationObjectFromCpu`, which rose 1.000 per host signal
  and 0 per submit. It no longer counts the VidSchi kind.
- **Pricing:** the priced GPU class is estimated submits plus presents
  plus host signals. Estimated submits are `QueuePacket` starts minus
  16.9 per `Present` (`PRESENT_PATH_PACKETS`), floored at 0.
- **Per frame:** the per-frame line adds estimated submits and host
  signals.
- **Test:** a new test failed before the change and passes after it.
  The pinned whole-report test was updated to the new labels. All 68
  tests pass.
- **Check on the `gcal-1` dump, before deletion:**
  - Estimated submits per frame: 1.2 in `p1`, `batch4` and `sig4` (true
    1), 4.2 in `p4` (true 4) and 16.1 in `p16` (true 16). Most of the
    0.1–0.2 excess is setup packets spread over the frames.
  - Host signals: 4.0 per frame in `sig4`.
  - A first version used 15.9, the `nopresent` difference, and
    overcounted by 1.2 per frame. It was replaced before any result used
    it.
- **Limits:**
  - The constant holds for this driver, hardware scheduling on, and a
    FIFO swapchain in a window. Another driver, scheduling mode or
    present mode needs its own calibration.
  - The estimate is not valid for a program that submits without
    presenting: `nopresent`'s fenced submits gave 2 packets each.
  - Earlier result files keep the old rows and are not re-priced. In
    the build trees of 2026-12-09 the old GPU class was 397 and 949
    events, all of the old CPU-signal kind, priced at 0.000–0.001 % of a
    core. The idle baseline has whole-machine rows only.

**Files.** On the owner's word of 2026-12-20, the trace, its dump and
the sampler's files were deleted with the run sheet's guarded lines,
after the completeness check had been recorded. The program's scratch
folder was removed after the run (`gpu-calib clean`).

## Planned runs (proposed)

Each needs the orchestration session's go;
the traced ones also need the owner at an elevated shell.

- **Done 2026-12-09:** the build traces again and the idle baseline
  below ran as `build-2`, `build-sys-2`, `idle-2` and `idle-sys-2`
  ([results](#idle-baseline-and-whole-build-traces-2026-12-09)). Their
  plans are kept as written.
- **Done 2026-12-09 16:53: 60 s of idle counters** (`idle-ctr-1`), see
  the idle counters paragraph under the 2026-12-09 results. It left one
  question open: the counter reads about three times the trace's idle
  system-call rate, unexplained.
- **Proposed: separate the counter-vs-trace gap**, idle machine, reader
  closed, host quiet. Two steps, cheapest first; both need the
  orchestration session's go.
  1. *Done 2026-12-09 16:57–16:59* as `idle-ctr-2` and `idle-ctr-3`
     (1000 vs 10000 ms): 127,765 and 78,280 calls/s, sampler 24.7 % and
     5.0 % of a core. 78,280/s met the refutation threshold written
     beforehand; the sampler's contribution to the gap stays unresolved
     (idle counters paragraph).
  2. *Done 2026-12-09 17:50 as `same-1`:* counter 0.80× the trace,
     as a ratio of averages over unequal windows; the order during the
     overlap is not fixed by the saved totals (see the same-minute
     paragraph). As proposed: *Owner at an elevated shell, hands off, 60 s:* sampler and `-Syscalls` trace in
     the same 60 s (`-WaitForTag`, no workload). Same moment, so time of
     day drops out; the trace also sees the sampler's own calls per
     process. If the counter still reads about 60,000/s more than the
     trace's whole-machine count, the two instruments count differently,
     and which one prices a crossing needs a separate check before the
     kernel's-space figures can stand.
  3. *Done 2026-12-10 07:11 as `same-2`:* trace counted over the
     counter's own window, idle machine; counter 0.995× the trace in
     the same window (0.773× against the trace's whole-span average):
     the instruments agree on system calls in this run; context switches
     not compared. The build-specific question stays open (see the
     same-window paragraph). A repeat records wall-clock time on both
     sides of each System read, saves a windowed context-switch count and
     the count of dump lines without a timestamp before deletion.
- **Before any further build repeat:** the analyzer saves the tree's
  calls, file events and scheduled CPU within the root's lifetime and,
  apart, after it (owner's review of 2026-12-09), and the whole machine's
  system calls inside the sampler's window, so the trace and sampler
  figures can be put on the same window. Use `--root-start PID SAMPLER_PID
  --root-lifetime` for the split and `--counter-window <sampler.csv>` for
  the aligned counts. The split uses the analyzer's existing file event
  groups and skips the split when the root's end is missing. Profile
  dumps with a selected root also request the split automatically.
- **The build traces again** (to put to the owner; plan corrected after
  the third review of 2026-12-08, which found the earlier one, system
  calls "in windows that overlap", impossible: Windows has one kernel
  logger, so a second capture refuses while the first runs, and a window
  started later misses the root's `P-Start`, which `--root-start` needs).
  Discord reader closed. Two builds, each traced by **one continuous
  capture** from before cargo starts to after it ends: B1 as before
  (no system calls, `-Seconds 180 -MaxFileMB 4096`: B1's merged trace
  was 1,874 MB, above the 1,280 MB size bound of the 2,048 MB default),
  and one with system calls, `-Seconds 150 -MaxFileMB 8192 -Syscalls`
  (about 6 GB expected for the kernel part from B2's rate, below the
  7,424 MB size bound, so the time bound comes first; `-Syscalls` is off
  by default, and without it the capture succeeds with no system-call
  entries, as the owner's review of 2026-12-08 found the earlier
  argument list would have). Each run's record keeps four things apart:
  - **Coverage**: a whole-build trace only if the dump holds both the
    root's `P-Start` and its `P-End` and the stop reason is time;
    otherwise a partial sample with its covered span.
  - **Losses**: `xperf -a tracestats` lost events and lost buffers,
    written down as numbers. A positive or unreadable count flags the
    run, and its totals are not used for the 1 % comparison without that
    flag beside them.
  - **System calls present** (the second build): the aggregate's tree
    row "system calls" holds a count, not "not traced"; otherwise the
    run does not count as the system-call build.
  - **CPU time, two ways**: the sampler's tree CPU time and the tree's
    scheduled CPU time from the trace's context switches (`crossings
    etw` prints it, and each price as a share of it), both saved with
    the percentages computed from each, so the denominator's effect on
    the 1 % comparison shows (owner's review of 2026-12-08: B1's sampler
    saw 339 of the trace's 536 processes).
  The two builds are separate runs: their figures are compared as two
  samples of the same build, not combined as parts of one. Analysis with
  `--root-start`. This replaces the provisional system-call sum and the
  unknown losses above.
- **An idle baseline** (the research question asks for one; the
  2026-12-07 traces were active desktop use and do not close it): a
  quiet machine, no lane building or measuring, the owner away from it,
  the Discord reader and other applications closed. One 120 s trace
  without system calls and one 60 s with them, plus 60 s of counters;
  the conditions recorded (process count, what still runs, free memory).
  Until it runs, the desktop figures stand as desktop load, not idle.
- **File-event calibration** (a single-file `rustc` program): open,
  duplicate a handle, read, write and close a scratch file a known number
  of times under a short trace, and compare the `FileIo` event kinds per
  known call, so the request-event list rests on a measurement.
  Prepared on 2026-12-11 with predictions and a run sheet
  ([section](#file-event-calibration-prepared-2026-12-11-not-run)).
  *Done 2026-12-12 as `fcal-1`*
  ([result](#result-fcal-1-2026-12-12)). The predictions held for six of
  eight phases; `flush` and `create-delete` refuted theirs. Revising
  `FILE_REQUESTS` and re-pricing the build rows wait for the owner.
- **GPU calibration** (design accepted in outline on 2026-12-08; program,
  predictions and run sheet prepared on 2026-12-13, dry run the same day:
  [section](#gpu-calibration-prepared-2026-12-13-not-run);
  *done 2026-12-19 as `gcal-1`*, [result](#result-gcal-1-2026-12-19):
  present, submit and host-signal mappings hold one to one, but a
  present adds about 16.9 queue packets per frame, and the old signal row
  also counted semaphore-free submits; analyzer revised on 2026-12-20):
  a windowed variant of the [Vulkan dispatch
  probe](../vulkan-dispatch/README.md) that runs a fixed number of
  frames, each with a known number of `vkQueueSubmit` calls, one
  `vkQueuePresentKHR` and a known number of fence and semaphore
  operations, under a short trace. Its counts per known call calibrate
  the DxgKrnl queue, present and signal rows and the frame metric before
  Meridian. It is a CMake/C++ build, not one of this lane's small `rustc`
  builds, so it needs the orchestration session's go, and it opens a
  window on the desktop, so it needs the owner at the machine.
- **Before Meridian** (owner, 2026-12-12). The [slow-frame analysis](../../research/workstation-performance/application.md#one-addition-to-the-meridian-analysis)
  is optional. Record the owner's choice before capture. If skipped,
  record the omission and keep the original run below. The deleted
  trace cannot be analyzed later.
  - If included, first confirm the proposed slow and typical intervals,
    minimum counts and rate ratio with the owner. Implement and test
    per-thread call counts, calibrated present intervals and scheduled
    CPU within each interval. The analyzer currently reports process
    totals and averages only. Test known counts at interval boundaries,
    split CPU spans, reused thread IDs, multiple streams, missing data
    and all three verdicts. Verify the dump fields during calibration.
  - Use only the trace with system calls for this comparison. Save and
    check the grouped distributions, exclusions and verdict (including
    reasons if inconclusive) before deleting the trace and dump.
- **Meridian:** the owner starts it as usual. After it has loaded, in a
  steady scene: 60 s of counters, one 30 s trace without system calls and
  one with them. Frames are counted from the process's presents once the
  calibration has validated that. Per frame: system calls in total and,
  once implemented (the report now sums per process), on the render
  thread; DxgKrnl events by kind. One session first; a second for spread
  only if the first shows it is needed. It stands without a draw-call
  count from the engine; if one becomes available, it is compared.
- **Build:** `cargo build --release --offline` of discord-wrapper's root
  crate (152 packages in its graph, bundled SQLite compiled from C; the
  build script runs `git rev-parse` and `git status` read-only), in
  `<lanes folder>\dw-kernel-build` (the folder that holds the lanes' checkouts), a detached worktree at `73554a4`
  that the orchestration session prepared for this. Not `--workspace`:
  the desktop crate needs a UI bundle that is not there. Each repeat
  starts from an empty `CARGO_TARGET_DIR` in the session scratchpad,
  deleted afterwards; no source in that folder is read or changed. Done:
  three counter-only runs (2026-12-07) and two traced runs (2026-12-08),
  above.

## Limits

- Windows rates only approximate what the applications would do on
  Tembrafo's interface, and Windows here runs under Hyper-V.
- Which Windows event becomes a cross-application call is not
  established; every priced figure here is an illustration under a
  stated mapping, not a measured cost.
- The counter level misses processes shorter than its interval and the
  last interval of each process; whole-machine rows include the sampler
  and every other session's work. Files written before 2026-12-08 have no
  creation times, so their trees used the rule the review found faulty.
- I/O operation counts include network and device I/O, not only files.
- The DxgKrnl rows count provider events by name and are not yet
  calibrated against known GPU work; events logged at interrupt time
  under the idle process belong to no tree.
- The desktop-load and test traces were analysed before `etw.rs` had any
  instance rule: events of a pid reused during those traces are listed
  under the name the trace first recorded for that pid, so their per-name
  rows may be slightly mixed; whole-machine rows are not affected. Their
  raw files are deleted, so they cannot be redone. The 2026-12-08 build
  traces' losses are unknown, and their machine-wide rows include the
  owner's Discord reader (above); the 2026-12-09 traces recorded 0 lost
  events with the reader closed, with the dump check's limits stated in
  their section.
- Tracing's own cost has not been separated from run-to-run variation.
