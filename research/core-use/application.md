# Core use on the desktop

Status: questions framed 2026-12-06; no literature verified yet. This note
holds the scope, questions and leads for the first session, which will
search the Internet for research ideas. Findings go in `research.md` once
their sources are checked.

The owner asked for an angle on how a desktop OS should use its CPU cores,
built on the seed's six scheduling and execution leads, R13–R18, and placed
beside the cache and memory work. It serves the
[performance priority](../../decision-log.md#2026-12-06---maximum-performance-for-selected-apps-is-a-research-priority):
the owner's selected apps (games and 3D rendering, local AI inference, and
builds and compiles) should reach maximum performance. The
[workstation target](../../decision-log.md#2026-11-30---target-an-interactive-workstation)
still holds: foreground latency under background load, with background
progress reported.

## Why core use and cache belong together here

The development PC has a Ryzen 7 5800X3D ([lab inventory](../../environment.md)).
By AMD's published specification, to be verified and recorded in the
inventory, it has eight Zen 3 cores with two hardware threads each, on one
core complex. All eight cores share one 96 MB L3 cache, 32 MB on the die
and 64 MB stacked on top. *Inference:* on this chip, choosing cores does not
choose a cache. Every core competes for the same L3 and the same memory
bandwidth, so giving an app its own cores leaves the cache shared. Splitting
the cache would need a separate mechanism, if the chip offers one. On
dual-complex parts such as the 7950X3D the trade-off differs: one complex
has the extra cache, the other higher clocks.

The cache and memory candidates in the [handoff](../../handoff.md) concern
the file cache and memory budgets. This angle adds the CPU's own caches and
memory bandwidth. Both ask how much a selected app loses to its neighbours,
and both report the neighbours' progress.

## Scope

In scope: how the OS assigns cores, hardware threads, CPU cache and memory
bandwidth among a few selected foreground apps and their background
neighbours on one desktop PC.

| Seed entry | What it offers this angle | Desktop question |
| --- | --- | --- |
| R13 Shenango | Reallocating cores among apps at microsecond intervals | Is dedicating cores to a game or an inference server worth what parked or shared cores lose, with only eight cores? |
| R14 Caladan | Reacting to interference in shared hardware, not only to CPU time | Which Zen 3 counters show L3 or memory-bandwidth interference quickly enough to act on, and what can the OS do about it? |
| R15 ghOSt | Scheduling policy outside the kernel, enforcement inside | Can a selected app bring its own policy for its own threads without harming fairness to the rest? |
| R16 Demikernel | Kernel-bypass I/O, which often spends a core on polling | When is a polling core worth one eighth of the CPU on a desktop, and for which app? |
| R17 Junction | A Linux-compatible runtime built on fast core reallocation | Can unmodified apps get the benefit, or only apps written for the mechanism? |
| R18 sched_ext | Loadable scheduling policies with a fallback to the default | Which desktop policies have been tried in practice, and what did gaming and interactive use gain? |

Hardware threads (SMT) belong in scope: two threads on one core share its
execution units and private caches. Clock speed and power belong only where
they change which cores to use. A busy core may lower the boost clock of
the others.

Out of scope here: GPU scheduling, framed in [GPU placement](../gpu/application.md);
timing side channels between cores, framed under R25 in the
[security note](../security/application.md#questions-for-the-deep-angles),
which this angle links instead of repeating; and multi-socket and NUMA
servers.

## Questions

1. **Reservation.** Does reserving cores, with or without their sibling
   hardware threads, keep a selected app's frame time, token rate or build
   time closer to its unloaded value than priority alone? What does the
   reservation cost the background, and how fast can cores move back when
   the app goes idle?
2. **Interference beyond CPU time.** How much of a selected app's slowdown
   under a background build comes from the shared L3 and memory bandwidth
   rather than from CPU time? Does a cache-heavy neighbour on its own cores
   still hurt a game's worst frames?
3. **Cache and bandwidth control.** The [bare-metal Linux inventory](../../experiments/boundary-probe/results/2026-12-07-linux-check/resctrl.txt)
   exposes L3 allocation and bandwidth limits on this 5800X3D. Do they
   [take effect](../workstation-performance/application.md#cache-and-bandwidth-controls),
   and do they beat reducing build parallelism at equal build progress?
4. **Who chooses.** What can the app tell the OS (hints, quality-of-service
   classes, deadlines), and what must the OS observe itself? This repeats
   the hint-versus-control comparison of
   [I01](../exokernel/application.md#proposed-experiments) for cores.
5. **Replaceable policy.** If selected apps may supply scheduling policy
   (R15, R18), what bounds it, and what happens when it stalls? This links
   to the [wall-less path](../isolation/application.md#option-d-two-application-paths),
   since an app trusted with its own memory may also want its own cores.
6. **Today's mechanisms.** What do Windows and Linux already offer, and how
   far do they get on this PC? This sets the baseline a new design must
   beat.

## Measuring "maximum performance"

The owner has not yet set the metric for each kind of app. A likely
reading, to be confirmed: frame time and its worst cases for games, tokens
per second and time to first token for local inference, and wall-clock
time for builds. Each experiment needs the owner's threshold before it
runs, as the handoff requires.

## First experiment (proposed)

On the stock Windows install, run a selected foreground workload with a
parallel build in the background. Compare four setups: the default
scheduler; background at lower priority or efficiency mode; the foreground
app on reserved cores, with and without their sibling threads; and the
reserved setup with an added neighbour that thrashes the L3. Record the
foreground metric's median and tail, the build's wall-clock time, and,
where available, L3 misses and memory bandwidth per core. A Linux live
boot with sched_ext would add policy experiments and needs the owner's
time.

Proposed verdict: if reserved cores hold the foreground tail within the
owner's threshold while the build slows by less than the owner's limit,
core reservation is a candidate mechanism for selected apps. If the tail
degrades even on reserved cores once the L3 neighbour runs, follow this
Windows experiment with the [Linux enforcement checks and comparison](../workstation-performance/application.md#cache-and-bandwidth-controls)
in question 3. The foreground workload could
reuse the renderer harness of the
[GPU placement experiment](../gpu/application.md#first-experiment).

## Leads to verify

These came from memory. Check each against a primary source before it
enters a note.

- The seed's papers: Shenango (NSDI 2019), Caladan (OSDI 2020), ghOSt
  (SOSP 2021), Demikernel (HotOS 2021, SOSP 2021), Junction (NSDI 2024),
  sched_ext (Linux 6.12).
- Core-aware runtimes: Arachne (OSDI 2018), Shinjuku (NSDI 2019),
  Skyloft (SOSP 2024).
- Desktop and gaming policies on sched_ext: `scx_lavd`, reportedly built
  for handheld gaming, and `scx_rusty`. Linux's EEVDF scheduler (6.6),
  `uclamp`, `cpuset` and `isolcpus`.
- Deployed desktop models: Apple's quality-of-service classes and
  asymmetric cores; Windows CPU sets, Game Mode and EcoQoS; Intel Thread
  Director; AMD's 3D V-Cache driver for dual-complex parts.
- Cache and bandwidth partitioning: Intel CAT and MBA; AMD Platform QoS
  enforcement on this Ryzen desktop CPU; studies of L3
  partitioning for latency-critical work, such as Heracles (ISCA 2015)
  and PARTIES (ASPLOS 2019).
- Zen 3 performance counters for L3 misses and memory traffic, and whether
  Windows exposes them without a custom driver.
- Earlier interactive-scheduling work, such as BVT and the Linux desktop
  latency debates, for what desktop schedulers already learned.

## Open owner questions

- Whether "those six entries" means R13–R18. This note assumes so.
- Which selected app is the foreground workload of the first experiment,
  and its threshold.
- Whether a Linux live boot for sched_ext experiments is acceptable, as
  for the [device observation](../../handoff.md).
