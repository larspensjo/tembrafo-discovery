# Research handoff

Start with the next step below when continuing the project. If the owner
names a topic, follow that topic in the [research backlog](research-backlog.md).
The [research workflow](research-workflow.md) explains where findings,
candidates, measurements, and decisions belong.

## Working method

The owner works incrementally. An AI agent does most of the research and the
owner reads the results. Plan one step at a time. When a step finishes, the
agent evaluates how to continue and the owner chooses the next step.

## Where things stand

The [decision log](decision-log.md) records the workstation scenario,
threat model and compatibility scope. See the [lab inventory](environment.md)
before interpreting guest results as physical-device measurements.

The [cache replay](experiments/cache-replay/README.md), [Rust revocation
model](experiments/revocation/README.md) and [Vulkan dispatch
probe](experiments/vulkan-dispatch/README.md) have run. The replay isolates
an admission-policy difference that appears only at a budget that just fits
the index. The Rust compiler catches two CPU-side mistakes. It accepts
dropping a buffer or misdelivering a completion while a device request is
outstanding. The probe ran one compute shader on the stock Windows driver.

The GPU investigation (R23–R24, I02, I15) identified an RTX 3070 Ti on the
development PC and compared ways to drive it. The GPU placement candidate
below tests placement on its stock Vulkan driver.
[Driver options](research/gpu/research.md#what-a-geforce-driver-needs-from-the-os)

On 2026-12-03 the handoff put isolation ahead of the policy experiments. The
synthesis ranks it first, it constrains the kernel more than cache or
placement policy does, and none of the R05–R10 papers has been read. The
policy experiments are easier to test once a kernel can run them.

## Next step

**Isolation foundations in the Rust systems (R07, R08, R10).** Read Theseus,
RedLeaf and Asterinas from the original papers, and their source where it
answers a question. For each system, record:

- which guarantees come from the language, from verification and from
  hardware;
- what code is trusted or unsafe, with its size where the authors report it;
- what it assumes about drivers and DMA;
- what the authors measured, on which hardware and against which baseline.

Answer the [questions left to R07, R08 and R10](research/security/application.md#questions-left-to-r05r10).
Put findings in `research/isolation/research.md` and candidates for Tembrafo
in `application.md` beside it, and link them from the backlog rows. Note
where RedLeaf's recovery bears on the two gaps the
[revocation model](experiments/revocation/README.md) accepts.
[Open question](synthesis.md#open-architectural-questions) ·
[Seed leads](sources/OS-Research-Seed.md#4-research-map-safety-isolation-and-evolvability)

## Candidates for later steps

Ordered by the 2026-12-03 recommendation. Each evaluation may reorder, merge
or drop them. Experiment candidates end with a proposed verdict. Before the
run, the owner confirms it and sets any threshold, as in the
[local-inference conditions](research/local-inference/application.md#three-conclusions-to-reach).

- **Boot a probe and measure isolation boundaries (R05, R06).** Boot a
  minimal Rust kernel in QEMU on the workstation with UEFI, serial output,
  paging and one interrupt. First check that QEMU runs with the Windows
  Hypervisor Platform, as the [lab inventory](environment.md) requires.
  Measure a call into another component in the same address space, a system
  call round trip, an address-space switch with and without PCID, and a
  message between two cores through shared memory. Cross-check guest timings
  against native measurements. Keep the probe small and move it to the OS
  repository if it grows into a kernel. Verdict: state which boundaries are
  cheap enough to cross on every request and which only per batch.
- **Driver containment and recovery (I15, R08).** Compare native and VM
  ownership when a driver fails with DMA outstanding. Include interrupt
  routing, ACPI and power management in the inventory of host services.
  First extend the [revocation model](experiments/revocation/README.md) with
  its candidate fixes for the two gaps it accepts. Start from the RedLeaf
  findings and the driver-VM and recovery evidence in the
  [GPU driver inventory](research/gpu/research.md#how-much-driver-does-one-operation-need).
  Verdict: for each ownership model, state whether it can establish that DMA
  has stopped and restore unaffected clients, and what it leaves to trusted
  host code.
- **Remaining isolation foundations (R05, R06, R09).** Read Singularity,
  seL4 and CHERI from the original papers. Neither PC has CHERI hardware, so
  record what transfers to x86-64. Verdict: for each component class in the
  driver inventory, state whether it needs language isolation, hardware
  isolation or both, and which evidence would change that.
- **Security against hostile applications (R25–R32, I17–I19).** Verify the
  leads and write `research/security/research.md`. Go deep only on the five
  angles inside the threat model, and frame the threat-model question for the
  synthesis.
  [Scope, questions and leads](research/security/application.md)
- **Barrelfish (R03).** Start with the original multikernel paper linked in
  the seed. Identify an operation the authors measured, the shared-state
  baseline, and the topology on which the result depended. Capture the
  evidence and limits in `research/barrelfish/research.md`. In
  `application.md` frame one question about coordinating resource allocation
  on the project's PC. Record the core-complex and cache topology of each
  machine first, since the result depended on topology.
  [Barrelfish lead](research-backlog.md#research-leads) ·
  [Existing allocator question](research/exokernel/application.md#open-questions)
- **Extend the cache replay (R01, I01).** Give the manager the option to
  bypass admission on the existing one-pass bit. Compare identical actions
  before adding hints. Test releasing a one-pass page after a hit separately
  from bypassing admission on a miss. Capture a build with semantic hints
  available at access time. Vary the budget for every workload, since the
  synthetic scan separates the policies only at four slots. Report foreground
  and background progress separately. The current real ZIP trace supplies a
  baseline without semantic annotations. Verdict: if bypass in the manager
  matches explicit control across budgets on the captured build, favor hints
  for this interface. A reproducible gap at the same budget and knowledge
  justifies more control.
  [Comparison rule](synthesis.md#application-specific-policy-and-system-wide-resource-control)
- **Time the misses on a shared device (R01).** Use the cache replay
  extension to select an informative workload for a timed run. Record device,
  software, cache conditions, and repetitions. Compare throughput and tail
  latency for each client. Cao's competing readers had similar I/O counts but
  different elapsed times, so trace counts alone leave the effect on the
  neighbor open. Record what the timed results change in the
  [policy comparison](synthesis.md#application-specific-policy-and-system-wide-resource-control).
  Verdict: if the neighbor's tail latency changes by more than the owner's
  threshold while its miss count stays the same, memory budgets alone do not
  isolate clients and device arbitration joins the comparison.
  [Competing-reader measurements](research/exokernel/research.md#related-research-on-caching-and-reclamation)
- **GPU placement experiment (I02, R23, R24).** Follow the
  [placement experiment](research/gpu/application.md#first-experiment) on the
  stock Windows driver. Build the renderer harness so that the local-inference
  experiment can reuse it. Verdict: a calibrated placement rule that beats
  both fixed policies on the held-out sequence supports a task model with
  placement. If placement pushes the renderer's frame time past the owner's
  threshold under every admission limit tried, system-wide GPU scheduling
  becomes a precondition.
- **Local inference (R33–R37, I20), after the security research.** Decide
  whether the OS gains anything from understanding local models. Reach the
  three conclusions on GPU arbitration, the value of a shared service, and
  whether that service needs new OS mechanisms. Running it after the security
  research lets it link those findings instead of repeating them. Its
  proposed experiment waits for the GPU placement renderer harness.
  [Scope, conditions and leads](research/local-inference/application.md)

## Parked

- **SSD segment-cleaning replay (R20–R22, I16).** Designed and
  self-contained, but outside the isolation and device-ownership questions
  the synthesis prioritizes. Run it when the owner names storage. Replay a
  build workload to see whether grouping files that will be deleted together
  reduces copying during cleaning.
  [Storage experiment](research/ssd-storage/application.md#first-experiment)

## Passing the work on

When a step finishes, link the result from the relevant backlog entry. Keep
the measurements in the experiment or topic note. Then:

1. Give the owner a short reading guide: what was found, which notes to read
   in what order, and what remains uncertain.
2. Evaluate how to continue. Compare two or three candidates, recommend one
   and say what it would answer.
3. Write the recommendation into the next step as one concrete question a
   session can answer. Mark it proposed until the owner confirms it, and
   update the candidates.
