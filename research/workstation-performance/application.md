# Where could Tembrafo save time on this workstation?

Proposals for the [existing research questions](../../research-backlog.md#project-ideas),
2026-12-12. The [measurement sequence](../../handoff.md#next-step) stands.
The owner chooses whether to add the Meridian analysis before capture.
All thresholds below are proposals for the owner to set before each run.
External documentation was checked on 2026-12-12.

Removing a wait just before a missed frame could matter even if it saves
little CPU over a minute. For builds, first check whether compiler workers
repeat enough file lookups to justify sharing an index.

## What the build already tells us

The [11 December profile](../../experiments/kernel-time-split/results/2026-12-11-build-prof-1.txt)
lets us cross-check the file-only part of the [crossing model](../../experiments/crossing-rates/README.md#idle-baseline-and-whole-build-traces-2026-12-09)
with counts and CPU from exactly the same interval. One Windows release
build of discord-wrapper took 105.27 s from root start to exit. Its process
tree accumulated 768.23 CPU seconds in that interval.

Suppose each counted event becomes one synchronous call to a separate file
service. Keep the kernel isolated and replace only those calls with local
ones. Using the project's [Ryzen 7 5800X3D probe](../../experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)
and local-call assumption, the modeled CPU saving is
`events × (984.5 − 1.1) ns`.

| Windows events counted in the tree | Count | Modeled CPU seconds saved | Share of tree CPU |
| --- | ---: | ---: | ---: |
| File requests only | 2,591,354 | 2.55 | 0.33% |
| Also count every Cleanup and Close | 4,296,354 | 4.23 | 0.55% |

This cross-check replaces no crossing-rate figure. [Stack sampling adds
overhead](../../experiments/kernel-time-split/README.md#tools). The
[published build-sys-2 scenarios](../../experiments/crossing-rates/README.md#idle-baseline-and-whole-build-traces-2026-12-09)
gave **0.35–0.72%** with the kernel isolated. Putting services in the
kernel's space and replacing system calls too gave **0.63–1.15%**.
Only some rows using the sampler's smaller CPU denominator reached 1%.
Those scenarios vary the event mapping, how file calls are counted and
the CPU denominator. None measures elapsed time saved. The mapping is
[awaiting calibration](../../experiments/crossing-rates/README.md#file-event-calibration-prepared-2026-12-11-not-run)
and the boundary price comes from a small working set in one bare-metal boot.

The [profile](../../experiments/kernel-time-split/README.md#results-2026-12-11)
also found 17.6% of the tree's samples in the kernel. The filter manager
appeared on 65.2% of the recorded kernel stacks. In 8.6% of kernel samples
the CPU was executing in that module. Neither figure tells us
how much work a different file interface could eliminate.

## One addition to the Meridian analysis

**Optional, decide before capture.** Follow the [Meridian run plan](../../experiments/crossing-rates/README.md#planned-runs-proposed).
The [analyzer](../../experiments/crossing-rates/etw.rs) currently divides
process totals by a present count. Per-thread and per-interval analysis
still needs implementation and tests. If omitted, report the planned
totals and leave clustering unanswered.

**Proposed test for the trace with system calls**

1. Use complete intervals from one calibrated presentation stream in
   the steady scene. Include the starting present timestamp and exclude
   the next. Verify the render thread independently of who presents.
   Count its system calls and intersect its scheduled CPU spans with
   each interval. Keep process totals separate.
2. Find the median duration of all complete intervals. **Typical**
   intervals last 0.9–1.1 times the median, inclusive. **Slow** intervals
   last at least 1.5 times the median. For each interval compute
   **calls per millisecond of scheduled render-thread CPU**.
   Compare group medians and report other intervals separately.
   Longer intervals alone give more room for calls.
3. Predict a slow-to-typical ratio of at least **1.25**. A smaller
   ratio refutes this prediction for this run. Require at least 30
   usable intervals in each group and a positive typical median rate.
   Exclude and count zero-CPU intervals. Insufficient data, lost events,
   ambiguous thread or stream identity, or incomplete CPU accounting
   leave the result inconclusive. At 120 Hz a 30 s capture gives about
   3,600 intervals and could still have too few slow ones.
4. Before deletion save the overall median duration, counts, exclusions,
   unmatched events and the median and p95 of duration, calls, scheduled
   CPU and rate per group. Record the ratio and verdict where available.
   Keep only aggregates in the repository.

For scale, at an **illustrative** 120 Hz, 1% of a frame is 83.3 µs.
It takes 85 serial service round trips replaced by local calls to reach
that amount at the prices above. A process could issue hundreds in parallel
and delay the frame by less. Neither the refresh rate nor the number of
critical calls is known for Meridian.

If the prediction holds, use a small renderer with known
frame IDs, work submissions and waits to test whether batching changes
the slow frames. If refuted, investigate waits and contention first.
An inconclusive run selects neither. Present intervals indicate pacing.
To identify a dependency, pair requests with completions and the consumer
that waited. [Argus (ATC 2021)](https://www.usenix.org/system/files/atc21-weng.pdf)
distinguished certain from ambiguous links when diagnosing macOS UI hangs.
The same distinction matters here when several frames overlap.

## Four mechanisms to test independently

### Read-only build inputs

I01, I05, I06. The [profile](../../experiments/kernel-time-split/results/2026-12-11-build-prof-1.txt)
found `rustc_driver` on 69.3% of recorded user stacks and `cl.exe` on
17.8%. Neither tells us how often workers look up the same input.

First, in a future approved build trace, group read-only opens and
directory listings by path and operation within one input version.
Within each compiler (`rustc` or `cl`), count the first worker's first
lookup, each new worker's first lookup (a cross-worker repeat) and all
later lookups by the same worker separately. Split by outcome (found,
absent, other error or unknown). Validate matching on known hits
and misses first. Count a multi-event listing once. Keep paths local to
the analysis and save only aggregates. If matching fails, the result is
inconclusive. Stop if fewer than 10% of eligible operations in each
compiler are repeats across workers. Among compilers above or at that
threshold, use the one with more such repeats to choose crate and
dependency directories or C headers.

Let compiler workers share a versioned directory index for a granted,
immutable source tree. They can answer repeated questions locally,
including “does this header exist here?” Keep generated files separate.
[BuildXL's two-phase lookup](https://github.com/microsoft/BuildXL/blob/main/Documentation/Wiki/Advanced-Features/Two-Phase-Cache-Lookup.md)
records reads, probes and directory enumerations for build caching. The
proposed experiment uses those observations to avoid repeated lookups
even during a clean build.

For Rust, change a dependency between views and verify which version
each worker reads. For C, resolve a header in the second include directory,
then add one of the same name to the first. The old view must stay consistent,
the next view must resolve the new input, and neither may reveal names
outside the grant. Compare ordinary warm filesystem lookups, a per-worker
cache and a shared index on identical inputs. Count index construction,
memory and update time.

**Proposed verdict.** Pursue the service only if median clean build time
including setup falls at least 5% against the faster baseline at equal
memory budget, with identical outputs and no stale or unauthorized reads.

### Brief polling between requests

I03, I21, R16. The [same bare-metal run, phase 2](../../experiments/boundary-probe/results/2026-12-07-baremetal-2.txt)
has block means of 85.56 ns for two spinning cores exchanging sequence
numbers and 984.50 ns for a mitigated address-space round trip on one
core. The first leaves out parking, wakeup, validation and service work,
and occupies a second processor. The difference is no estimate of IPC
speedup. Even the larger file scenario above offers only 4.23 CPU seconds
of modeled savings over 105.27 s. Spending more than that spinning would
erase the CPU saving from removing those crossings alone.

[URPC §4.3](https://homes.cs.washington.edu/~tom/pubs/urpc.pdf)
showed how client and server load changed null-call latency on DEC Firefly.
Linux [SQPOLL](https://man7.org/linux/man-pages/man2/io_uring_setup.2.html)
already lets a submission poller sleep after inactivity.

Try a bounded shared queue between isolated processes doing the same
validated metadata lookup. Fix batching and vary only the wait policy
from immediate sleep to brief polling to continuous polling. Replay even
and bursty arrivals at the same mean rate. Measure p99 reply latency
including the first request after idle, CPU on both sides and background
build progress. Test a producer posting just as the consumer sleeps for
lost wakeups.

**Proposed verdict.** Keep brief polling if bursty p99 reply latency
falls at least 10% versus immediate sleep at the same combined CPU budget,
with no lost wakeups and at most 5% longer background builds.

### CPU budgets that follow requests

I06, I10, I17. An interactive client can have priority yet wait behind a background
client in a shared service. [seL4 scheduling contexts, §§3.5 and 4.4](https://trustworthy.systems/publications/full_text/Lyons_MAH_18.pdf)
let a passive server spend the caller's CPU budget until reply.
[The MCS API](https://docs.sel4.systems/Tutorials/mcs.html) tracks that
donation through reply objects. The paper ties the budget to a core.
A server that stays on a different core, as in the polling experiment,
would need a different accounting rule.

Model two clients and a CPU-only service on one core. Hold queue order fixed while
comparing a service budget with charging each caller. Then vary priority
independently. Inject a nested call, cancellation and a client claiming
every request is urgent. Check for double spending, stranded budget and
background starvation. A CPU budget cannot preempt an already submitted
GPU job.

**Proposed verdict.** A performance case needs at least 10% lower
foreground p99 reply latency than priority alone at equal total budget,
at least 95% of baseline background throughput and no accounting errors.
Assess enforceable per-client spending separately even if latency ties.

### Replacing obsolete work

I02, I03, I20. A camera preview and a spelling suggestion for a paragraph
can lose their value when the input changes. [Vulkan mailbox presentation](https://docs.vulkan.org/refpages/latest/refpages/source/VkPresentModeKHR.html)
replaces a pending presentation request. Move that choice earlier, before
spending GPU time. Give each client a bounded number of streams, each with
one pending slot. A newer revision can replace that client's pending work.
Keep writes, simulation steps and dependent token sequences ordered.

An illustrative stress case is a 6 ms job with an update every 4 ms.
FIFO falls behind. Restarting on every update can prevent any completion.
Finishing one job while replacing only the pending job keeps completions
coming. Never apply a stale correction to edited text. Superseding a
result cannot cancel an outstanding device access. Require trusted
completion or confirmed quiescence before reusing a submitted buffer.
In the [containment model](../../synthesis.md#resource-validity-under-revocation),
reassigning its frame to another client requires removing the device
mapping, invalidating it and finishing `COMPLETION_WAIT`.

Replay bursts and pauses. Compare FIFO, producer-side coalescing and
replacement at a shared service. Measure age of the displayed preview,
time to a valid suggestion after typing stops, wasted GPU time and
another client's progress.

**Proposed verdict.** For each workload, require at least 10% lower p95
preview age or p95 time to a valid suggestion, respectively, versus the
better of FIFO and producer coalescing. Require at least 95% of that
baseline's neighbour throughput and evidence of work saved after handoff.

## Cache and bandwidth controls

I21. The [core-use brief](../core-use/application.md#questions) asks
whether this processor exposes cache and bandwidth controls. The later
[Linux inventory](../../experiments/boundary-probe/results/2026-12-07-linux-check/resctrl.txt)
already shows an L3 mask of `ffff`, 16 classes, occupancy and bandwidth
monitoring, and bandwidth allocation. [Enforcement on this chip](../security/research.md#what-partitioning-and-flushing-can-close-r25)
remains unverified. This Linux comparison follows the [Windows reservation
experiment](../core-use/application.md#first-experiment-proposed).

On bare metal, fix core placement and SMT. Test one control at a time
with unrestricted, restricted and restored settings. Narrow the L3 mask
for a cache-filling worker and check that its warmed `llc_occupancy`
falls. For a streaming worker, cap bandwidth below measured demand and
check that the change in `mbm_total_bytes` per second falls. Repeat and
require a drop beyond unrestricted run-to-run variation and recovery
after restoration. If a counter is unavailable or the effect cannot be
reproduced, mark that control inconclusive and omit it from the comparison.

For controls that pass, measure a renderer beside a build. Compare full
sharing, restricting only background L3 allocation, and limiting only
background bandwidth. Include a simpler control with fewer build workers
matched for build progress. Record foreground p99, occupancy, traffic and
clock rates. [Linux resctrl](https://docs.kernel.org/filesystems/resctrl.html)
describes the controls. [AMD's mask semantics](../security/research.md#what-partitioning-and-flushing-can-close-r25)
give no basis for treating each bit as a fixed number of MiB or a latency
improvement as evidence of confidentiality.

**Proposed verdict.** Prefer a hardware control only if it lowers p99
frame time at least 10% versus fewer workers with build throughput
within 5%. Without a matched comparison, leave the choice open.
