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
first isolation session read Theseus (R07), RedLeaf (R08), Asterinas (R10)
and Linux `rust_binder` CVE records from primary papers and source. None of
the three Rust systems alone satisfies Tembrafo's threat model (hostile apps
and faulty DMA drivers): Theseus and RedLeaf omit hardware address spaces
and IOMMU protection (and RedLeaf tested recovery only on an in-memory block
device), while Asterinas shrinks its kernel memory-safety TCB to 14.0% via
`OSTD` but lacks intra-kernel driver restart, shares one global IOMMU page
table across all PCI devices, and has an unimplemented IOTLB flush `FIXME`.
[Isolation findings](research/isolation/research.md) ·
[Isolation candidates](research/isolation/application.md)

## Next step

**Proposed: Remaining isolation foundations (R05, R06, R09).** *Proposed on
2026-12-03; awaiting owner confirmation.* Can hardware-isolated capability
enforcement (seL4), language/channel contracts (Singularity) or hardware
capabilities/tagging (CHERI, Apple MIE, x86 ChkTag) close the gaps left by
the Rust systems—specifically bounding hostile applications, revoking
authority and isolating faulty drivers—on Tembrafo's x86-64 workstation?

Read Singularity (R05), seL4 (R06) and CHERI (R09) from the original papers
and current verification/silicon documentation. Record for each system:

- which guarantees come from the language, from formal verification and from
  hardware;
- what lies inside and outside the trusted or verified boundary;
- how capability delegation, revocation and driver/DMA isolation work and
  what they cost;
- what transfers to Tembrafo's x86-64 workstation (which has no CHERI
  hardware).

Answer the [questions left to R05, R06 and R09](research/security/application.md#questions-left-to-r05r10).
Add findings to [research/isolation/research.md](research/isolation/research.md),
link them from the backlog rows, and update
[research/isolation/application.md](research/isolation/application.md) with a
component-class verdict: for each class in the
[driver inventory](research/gpu/research.md#how-much-driver-does-one-operation-need)
plus hostile applications and policy modules, state whether it needs language
isolation, hardware isolation or both, and which evidence would change that.

## Candidates for later steps

Ordered by the 2026-12-03 evaluation. Each evaluation may reorder, merge or
drop them. Experiment candidates end with a proposed verdict. Before the run,
the owner confirms it and sets any threshold, as in the
[local-inference conditions](research/local-inference/application.md#three-conclusions-to-reach).

- **Driver containment and recovery (I15, R08).** Directly follows up the
  DMA-in-flight gap exposed in RedLeaf and Asterinas. First extend the
  [revocation model](experiments/revocation/README.md) with candidate fixes
  for `drop_in_flight` and `wrong_region`—incorporating the
  [RedLeaf/Asterinas constraints](research/isolation/application.md#bearing-on-the-revocation-model)
  (runtime-held untyped buffers, bound completion identity, non-`Drop` safety
  under `mem::forget`). Then compare native (per-device IOMMU + IOTLB flush +
  PCIe FLR) and driver-VM ownership when a driver fails with DMA outstanding,
  including interrupt routing, ACPI and power management in the host-service
  inventory. Verdict: for each ownership model, state whether it can
  establish that DMA has stopped and restore unaffected clients, and what it
  leaves to trusted host code.
- **Boot a probe and measure isolation boundaries (R05, R06).** Boot a
  minimal Rust kernel in QEMU on the workstation with UEFI, serial output,
  paging and one interrupt. First check that QEMU runs with the Windows
  Hypervisor Platform, as the [lab inventory](environment.md) requires.
  Measure a call into another component in the same address space, a system
  call round trip, an address-space switch with and without PCID, and a
  message between two cores through shared memory—replacing RedLeaf's 2014
  Haswell and Asterinas's PCID-disabled single-core VM baselines with local
  Ryzen 7 5800X3D numbers. Cross-check guest timings against native
  measurements. Keep the probe small and move it to the OS repository if it
  grows into a kernel. Verdict: state which boundaries are cheap enough to
  cross on every request and which only per batch.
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
