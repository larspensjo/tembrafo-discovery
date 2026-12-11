# Where the build's kernel and system time goes

**Status, 2026-12-11.** Run: a 30 s test trace and one build trace with
CPU samples and stacks; see [Results](#results-2026-12-11). The
predictions and their dated amendment are unchanged since before the
runs. The experiment covers crossing
rates (R05, R06) and relates to R17 (which semantics account for most of
the cost of running existing applications).

## Question

The owner's observation, about 15 years ago: the same server (Ephenation),
same toolchain, same hardware, dual boot, built in about half the time on
Ubuntu as on Windows. Much has changed since; this records an anecdote,
not a measurement.

The crossing-rate work models the saving from cheaper crossings for one
traced build (`build-sys-2`) at 0.35–1.15 % of the build tree's CPU,
depending on the file-event mapping, the service placement and the CPU
denominator; system call entries alone, each priced at the boundary
probe's bare-metal 189.1 ns, come to 0.348 % of the tree's scheduled CPU
([crossing rates](../crossing-rates/README.md#idle-baseline-and-whole-build-traces-2026-12-09),
"Priced from one build").
These are model estimates, not a measurement of Windows' own entry and
return, so they suggest but do not show that a factor of two in build
time cannot come from the entry into the kernel. The question
here: **for the traced discord-wrapper build, where does the kernel-side
and system time go?** Split, as far as a trace can show it, into process
creation and exit, file open, close and metadata, filter drivers and the
scanner's own process, memory management, and the rest, set against the
build's user-mode CPU and its wall time.

Candidates named from general knowledge, measured by nobody here: process
creation (538 processes in the traced build), the file-open path through
the filter-driver stack including the virus scanner, and file-system
metadata operations.

**A challenge to the framing.** A factor in *wall* time need not appear
as CPU in the build's processes. A synchronous scan on file open blocks
the opening thread while the scanner's own process does the work: the
build waits, its CPU does not grow, and the time shows as the scanner's
CPU plus the build's waiting. Process creation can likewise sit on the
build's critical path while costing little CPU. So the split needs the
build's waiting and who ended each wait, not only where its CPU went.

## What a trace can show with the tools at hand

| Part of the split | How | Without Microsoft symbols |
|---|---|---|
| Kernel vs user CPU per process | `PROFILE` sampled instruction pointers (1 kHz per CPU); kernel addresses vs user addresses | yes |
| CPU per kernel module (ntoskrnl, ntfs.sys, fltmgr.sys, WdFilter.sys, …) | sample's module, from the image loads already traced | yes, module level |
| Filter-driver time *including* what it calls | `-stackwalk Profile`: a sample counts for every module on its stack | yes, module level |
| The scanner's own CPU (MsMpEng.exe) during the build | profile samples or context switches per process | yes |
| Build waiting on the scanner or on process creation | `DISPATCHER` (ReadyThread): which thread ended each wait; CSwitch wait reasons | yes, by process |
| Which system call a kernel sample serves | the exported `Nt*` handler on the stack, matched against the export table of the local `ntoskrnl.exe` | partly: exported handlers only; `NtCreateUserProcess` is not exported; needs analyzer work and a check that the local file matches the running kernel |
| Process creation, memory management, scheduler inside ntoskrnl | function names | **no**: needs symbols |
| What Linux would do | — | **no**: needs the same build on Linux |

Not shown at all: the conditions of 15 years ago, and what the build
would cost with the scanner or filters changed (Lars's settings only).

**Tool changes needed (orchestration session reads, owner reviews):**

- `trace-admin.ps1`: a `-CpuSamples` switch adding `PROFILE+DISPATCHER` to the
  kernel flags and `-stackwalk Profile` to the kernel session. Small, with
  tests; the reviewed script is not usable unchanged.
- `etw.rs`/`crossings.rs`: parse `SampledProfile`, `Stack` and
  `ReadyThread` rows; report per process (tree, MsMpEng.exe, System, rest)
  user vs kernel samples, kernel samples per module (exclusive and
  inclusive), and the tree's wait time split by the readying process.
  Fixture tests first. The dump's stack and profile row layouts are not
  yet seen on this machine; a 30 s test trace settles them.

**Expected size and cost.** 16 logical processors × 1,000 samples/s ×
about 150 s is about 2.4 M samples; with stacks, roughly 0.5–1.5 GB on top
of the 1.26 GB of the build trace without system calls, so 2–3.5 GB for
the kernel part (cap 8,192 MB, no `-Syscalls` in the same run). The dump
text will be several times larger; disk is ample (about 170 GB free).
Stack walking costs CPU per sample: the run's build CPU and wall time are
compared with `build-2` (94 s, about 727 s scheduled CPU) to state the
observer effect, and no figure from this run replaces a crossing-rate
figure.

## Predictions (written 2026-12-10, before any run)

- Kernel-mode share of the build tree's sampled CPU: 8–25 %.
- Of the tree's kernel samples, inclusive by stack: frames of fltmgr.sys
  (filter stack, including WdFilter.sys) 10–40 %; ntfs.sys 10–35 %; the
  rest ntoskrnl and other modules.
- MsMpEng.exe CPU during the build: 2–15 % of the tree's CPU.
- Tree time spent waiting and readied by MsMpEng.exe: a measurable share,
  1–10 % of the build's wall time summed over its busy threads (low
  confidence; no earlier measurement).
- The crossings themselves: 13.44 M system calls (from `build-sys-2`, a
  different run) × 189 ns ≈ 2.5 s, under 10 % of the tree's kernel time.

**What would refute "the cost is behind the crossing":** the tree's kernel
CPU at most twice the priced crossing time (≤ 5 s, about 0.7 % of build
CPU). Then entering the kernel, not the work behind it, would be most of
the kernel time.

**What would rule out the kernel and scanner as the source of a large
factor on this build:** tree kernel CPU plus MsMpEng.exe CPU plus the
tree's waits readied by the scanner together under 10 % of the build. Any
large Windows-vs-Linux factor would then have to come from elsewhere
(user-mode toolchain differences such as the linker or allocator, or the
build's critical path), which this trace shows only by user-mode module.

## Amendment of 2026-12-11, before any run

The predictions and the two conditions above stand as written on
2026-12-10. The owner's review of the staged changes (2026-12-11) found
that several of them name no denominator or interval, or read
overlapping figures as shares. This amendment says how each is checked.
It was written before any `-CpuSamples` trace, so no data informed it.
Where it replaces a condition, the replacement governs the analysis and
the original stays above for the record.

1. **One build interval.** "During the build" means the root's lifetime
   in the trace (the report's `within root lifetime` lines). The tree's
   samples and MsMpEng.exe's samples are both counted over that
   interval. The scanner's whole-trace figure is reported too but is not
   used for any prediction.
   - Kernel share (8–25 %): tree kernel samples ÷ tree samples, within
     the root lifetime.
   - Scanner (2–15 %): MsMpEng.exe samples ÷ tree samples, both within
     the root lifetime.
   - Waits readied by the scanner (1–10 %): the tree's waiting time
     readied by MsMpEng.exe ÷ the tree's summed thread time, that is
     scheduled CPU plus all waiting and ready time, within the root
     lifetime. All three figures are in the report.
2. **Inclusive module figures are not shares that add up.** A sample
   whose stack holds fltmgr.sys, ntfs.sys and ntoskrnl.exe frames counts
   once for each, and a WdFilter.sys frame does not imply a fltmgr.sys
   frame. Each figure is the share of the tree's kernel samples with a
   stack, within the root lifetime, whose stack holds that module:
   - fltmgr.sys: 10–40 % (the original range, now for fltmgr.sys alone);
   - ntfs.sys: 10–35 %;
   - WdFilter.sys and ntoskrnl.exe: reported, no prediction. ntoskrnl.exe
     is on nearly every kernel stack, so its figure carries little
     information.

   There is no "rest": inclusive figures have no residual. A figure for
   "any filter module", counted once per sample, would need analyzer work
   and is not claimed.
3. **The rule-out condition is replaced by separate figures.** The 10 %
   test added CPU seconds to summed thread waits without naming a
   denominator. A worker blocked on kernel I/O and readied by System
   shows little tree kernel CPU, little scanner CPU and no wait readied by
   the scanner, so all three terms can be small while the wall-time
   effect is large. In its place, reported separately with the
   denominators of item 1: the tree's kernel share; the scanner's samples
   relative to the tree's; and the tree's waiting time per readying class
   (tree, MsMpEng.exe, System, interrupt or DPC, rest, unknown). The
   conclusion is limited to the activity observed. Small figures mean
   that the build's own kernel CPU, the scanner's CPU and the waits the
   scanner ended were small in this build. They do not rule out a
   wall-time effect of the kernel or the scanner. That needs
   critical-path evidence or a comparison run (a scanner exclusion, a Dev
   Drive or the Linux build, the owner's options below).
4. **The crossing figures are model estimates.** 0.35–1.15 % are modeled
   savings for `build-sys-2` under different file-event mappings, service
   placements and CPU denominators. 189.1 ns is the boundary probe's
   bare-metal price per system call, not a measured Windows entry and
   return. The 5 s threshold (13.44 M calls from `build-sys-2`, a
   different run, × 189.1 ns) therefore compares this run's sampled
   kernel CPU with a model. It cannot establish how long Windows spent
   entering and leaving the kernel, and it does not explain the historical
   Linux comparison. The refutation condition above stays, read as that
   model comparison.

## Run sheet (proposed; needs the orchestration session's go)

1. **Code** (writing and small `rustc` builds only): the two tool changes
   above, failing tests first; the orchestration session reads the
   diff; the owner reviews and commits.
2. **Worktree:** `<lanes folder>\dw-kernel-build` recreated at
   `73554a4` through the discord-wrapper lane (asked of the orchestration
   session).
3. **Host quiet**, reader closed, other lanes holding.
4. **Owner, elevated, about 3 min:** a 30 s test trace with `-CpuSamples`, no
   build, hands off. Settles the dump's row layouts and the size rate;
   then the analyzer's parsing is checked against it before the build.
5. **Owner, elevated, about 5 min:** the build trace,
   `-Tag build-prof-1 -Seconds 180 -MaxFileMB 8192 -CpuSamples`, with the
   sampler starting `cargo build` inside it as for `build-2`.
6. **Analysis, then deletion** after the recorded completeness check
   (per class, the count of dump lines without a timestamp, endpoints).

The owner's time at the elevated shell: about 10 minutes in two sittings,
plus the review of the tool changes.

## Results, 2026-12-11

One build trace with CPU samples and stacks (`build-prof-1`), after a 30 s
test trace (`prof-test-1`). Both were complete. No events or buffers
were lost, and each event class the analysis uses has as many dump rows as
xperf's own count: sampled profiles, stack walks (stack starts in the
dump), context switches, ready-thread events, image load, unload and
rundown, process and thread start, end and rundown, and each priced file
class. The stack, image, process and thread counts were checked after the
review of 2026-12-11, before any trace was deleted. Aggregates,
host state and the completeness check:
[results/2026-12-11-build-prof-1.txt](results/2026-12-11-build-prof-1.txt).
The analyzer's two layout fixes (image events with `BaseAddr` and
`EndAddr`; the `InDPC` column of `ReadyThread`) were made after seeing the
test trace's layout and before the build trace's data was read.

Interval: the root's lifetime, 105.27 s. Within it the tree used 768.2 s
of scheduled CPU and 765,847 samples (1 sample = 1 ms of a busy CPU; the
two agree to 0.3 %).

| Prediction (2026-12-10; how checked: amendment of 2026-12-11) | Measured | Verdict |
| --- | --- | --- |
| Kernel share of the tree's sampled CPU 8–25 % | 17.6 % (134,733 of 765,847) | within |
| fltmgr.sys on the stack of the tree's kernel samples 10–40 % | 65.2 % | **refuted**, far above |
| ntfs.sys, same measure, 10–35 % | 24.2 % | within |
| MsMpEng.exe samples ÷ tree samples 2–15 % | 8.5 % (64,998) | within |
| Tree waiting readied by MsMpEng.exe ÷ summed thread time 1–10 % (low confidence) | 0.45 % (38.75 s of 8,692.9 s; 8,824 waits); denominator as measured, see below | **refuted**, below |
| 13.44 M × 189.1 ns ≈ 2.5 s under 10 % of the tree's kernel time | 2.5 s of about 135 s = 1.9 % | within |

**"The cost is behind the crossing"** (refuted if tree kernel CPU ≤ 5 s):
about 135 s, so not refuted. Read as the amendment says: this compares
sampled kernel CPU with a model of the crossing, not with a measured
entry and return.

**The denominator as measured.** The amendment defined summed thread
time as scheduled CPU plus all waiting and ready time. The analyzer
counts only completed waits, each from a switch-out in the Waiting state
to the next switch-in. So 8,692.9 s is scheduled CPU plus the waiting and
ready parts of completed waits. It leaves out the ready time of preempted
threads, waits still open at either end of the trace, and the 484
switch-outs whose state was undecodable. The coverage gap is not
measured. The verdict stands on this measured basis: the scanner's share
of a larger denominator would only be smaller.

**The figures that replace the rule-out test** (amendment item 3):
kernel share 17.6 %; scanner 8.5 % of the tree's samples; the tree's
summed thread time of 8,692.9 s (as measured) split by who ended the
wait: the tree itself 61.2 %, System 13.7 % (660 waits, 1,194.5 s),
Idle/interrupt or DPC 13.5 %, other processes 1.7 %, the scanner 0.45 %.
The Idle/interrupt or DPC bucket holds readies marked as from a DPC and
ordinary readies by the Idle process (pid 0). The totals do not split
the two. On the scanner's
direct part, small. On the rest, this run says nothing about wall time: no
critical-path analysis was made. So this run does not rule out the kernel
or the scanner as the source of a factor in wall time.

**What the kernel time is.** Of the tree's kernel samples, 98 % have
ntoskrnl.exe on the stack and 75 % are in it. The file-system path is
large: fltmgr.sys (the filter manager) is on 65 % of the kernel stacks,
ntfs.sys on 24 %, luafv.sys (UAC file virtualization) on 17 %, wof.sys
and bindflt.sys on 6–7 % each. The scanner's own filter, WdFilter.sys, is
on 3.8 %, and in the sampled IP 1.1 %. So about two thirds of the build's
kernel CPU, about 11–12 % of its whole CPU, passes through the filter
manager. Most of it is not attributed to the scanner's filter. What
fltmgr.sys does in those samples needs symbols (not approved), so this
is the module-level reading only.

**Not explained, recorded:** the build trace has 12,408 samples on the
Idle process (the test trace has none); 484 switch-outs with an
undecodable wait state are left out of the wait totals.

**Observer effect,** against `build-2` (2026-12-09: same commit, same
flags without `PROFILE+DISPATCHER`). Root interval 105.27 s against
95.03 s, 10.8 % longer. The whole tree's scheduled CPU in each trace is
768.25 s against 725.71 s, 5.9 % more. The sampler's tree CPU is 625.33 s
against 592.47 s, 5.5 % more. Each is one run, so this mixes stack
sampling's cost with run-to-run spread.

## Tools

`trace-admin.ps1 -CpuSamples` adds `PROFILE+DISPATCHER` and `-stackwalk Profile`
to the kernel session. Stack walking adds CPU per sample. Use the existing
crossing-rate runs for crossing-rate figures.

The profile code only looks up the analyzer's process table and never adds
to it, so profile rows cannot change the existing report's figures; a row
whose pid has no process instance keeps its pid and name and is never part
of the measured tree (fixed after the pointed check of 2026-12-10; profile
rows the dump's header does not describe count as undecoded events, as
before).

`crossings etw` reports sampled user and kernel CPU by process class,
exclusive IP and inclusive stack attribution by module, and completed waits
by readying process and wait reason. Inclusive shares use samples with a
linked stack and include the sampled IP's module. Wait figures require
`ReadyThread` rows with a recognized layout. In those dumps a completed
wait without a matching `ReadyThread` is reported as unknown, with its
full interval in waiting time. Per-class figures cover waits with both a
switch-out and a switch-in in the trace, so waits open at either boundary
are excluded. For a selected root in a profile dump, the report splits
tree counts and time at the root's end. Use `--root-lifetime` to request
that split on older dumps.
The split also reports MsMpEng.exe's samples within the root lifetime and
after it, so the scanner and the tree are compared over one interval.
`--counter-window <csv>` adds whole-machine counts over the two bounding
sampler snapshots, aligned through the workload's `P-Start`, and the
samples per process class over that window. A sampler run that the
counter CLI flags (failed workload, unfinished sampler, trace ended under
the workload) is refused on the same terms. `--allow-flagged` reports it
anyway, with each reason printed as `counter window FLAGGED`.

Fixes from the owner's review of 2026-12-11:
- A frame printed after its sample is resolved against the images mapped
  at the sample's time. An address with no image mapped then stays
  unmapped.
- A frame printed before its sample at the same timestamp and thread is
  kept until that sample arrives or the dump moves past the timestamp.
  So the row order at a shared timestamp no longer changes the result,
  and a key shared by several samples stays ambiguous.
- Wait totals need at least one decoded non-idle switch-out state. With
  none, waits are reported as unavailable, not as zero. Switch-outs whose
  state cannot be decoded are counted and named as left out
  (`waits partial`).
- An image event layout the header describes wrongly costs only the
  module attribution. The sample counts and other sections are still
  reported.

Kernel samples taken during a DPC or interrupt count toward the
interrupted process because `-CpuSamples` leaves the `DPC` and `INTERRUPT`
flags off. When the dump lacks a recognized readying-context column,
waits readied from a DPC or interrupt are also attributed to the
interrupted process. A flags column is an assumed candidate. Its values
stay undecoded until the 30 s test trace establishes the real context
field and its meaning.

The dump layouts in the fixtures are assumptions. Check the columns and
wait state values against the 30 s test trace before the build run. The
candidates include `SampledProfile` with `PrgrmCtr` and optional `Count`
(which must be 1), `Stack, TimeStamp, ThreadID, No., Address, Image!Function`,
`ReadyThread` with `Rdy TID`, and `CSwitch` with `OldState` and `Wait Reason`.
The assumed image event names are `ImageLoad`, `ImageUnload`, `ImageDCStart`,
`Image/Load`, `Image/Unload`, `Image/DCStart`, `I-Start`, `I-End`,
`I-DCStart`, and `I-DCEnd`. Module attribution requires an image mapping.
Stack linkage requires an exact timestamp and thread ID match. Stack
timestamps may differ from sample timestamps without the dumper's
`-stacktimeshifting` option. The 30 s trace will check whether the option
is needed for this dump. A refused layout leaves the other report sections
available.

## Options outside this plan (the owner's call)

- **Scanner exclusion for the build folder, or a Dev Drive:** a direct A/B
  of the scanner's effect on wall time. The most direct test of the
  scanner's share. Changes security settings, so only the owner decides.
- **Microsoft symbols:** function-level split inside ntoskrnl, fltmgr.sys
  and WdFilter.sys (process creation, memory management, scheduler).
  Downloads are not approved.
- **The same build on Linux from the LINUXLIVE stick:** today's actual
  Windows-vs-Linux comparison, with `perf` for the kernel split. A
  bare-metal boot: the owner's word and the orchestration session's
  all-clear.
