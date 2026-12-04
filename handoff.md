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
first isolation session covered Theseus (R07), RedLeaf (R08), Asterinas
(R10) and Linux `rust_binder` CVEs from primary papers, CNA records and
pinned source revisions, and updated the synthesis and revocation candidates.
[Isolation findings](research/isolation/research.md) ·
[Isolation candidates](research/isolation/application.md)

The second isolation session, also on 2026-12-03, covered Singularity (R05),
seL4 (R06) and CHERI (R09), with a short map entry on hardware memory
tagging. None of the six systems makes DMA safe. seL4 verifies only C-level
functional correctness on x86-64 and supports neither the AMD IOMMU nor
AMD-V. Singularity's language isolation depended on every program arriving
as verifiable bytecode; for Tembrafo, such isolation would rest on a checked
format's verifier, not on where compilation runs. CHERI's revocation must
cancel or wait for asynchronous I/O and cannot reach devices. The scoped
verdict keeps the MMU for hostile applications and adds two candidate fixes to the revocation
model. The owner accepted safe Rust and tested permission rules before
proof for the kernel core, and two application paths: hardware walls first
for every app, with a locally compiled, wall-less path for selected apps
decided after the boundary probe and R25.
[Option D](research/isolation/application.md#option-d-two-application-paths)
[Singularity](research/isolation/singularity.md) ·
[seL4](research/isolation/sel4.md) · [CHERI](research/isolation/cheri.md) ·
[What R05, R06 and R09 change](research/isolation/application.md#what-r05-r06-and-r09-change) ·
[Owner questions](research/isolation/application.md#open-owner-questions)

## Next step

**Proposed: Driver containment and recovery (I15, R08).** *Proposed on
2026-12-03 after the R05, R06 and R09 session; awaiting owner confirmation.*
When a driver on Tembrafo's workstation fails with DMA outstanding, what
must the runtime observe before it releases the driver's buffers or reuses
its queues and I/O addresses? Can children-before-reclamation accounting and
per-submission completion matching close `drop_in_flight` and
`wrong_region` in the [revocation model](experiments/revocation/README.md)?

1. Extend the revocation model with the two candidate fixes from the
   [revocation bearing](research/isolation/application.md#bearing-on-the-revocation-model):
   - Record each outstanding request and device mapping as a child of its
     region. Allow discard to reclaim the whole region only when it has no
     children, as seL4 does before resetting an untyped region. New
     submissions to a region that has children stay legal.
   - Have the trusted runtime consume exactly one outstanding submission
     per completion. Identify it by the key the device reports, such as
     the NVMe submission queue and command identifiers. Bind the
     submission to its region and generation when it is submitted, and
     state when a key may be reused.
   - Exercise duplicate, out-of-order and post-reset completions.
   - Keep the RedLeaf and Asterinas constraints: runtime-held untyped
     buffers, device-reported completion identity, and no reliance on
     `Drop` under `mem::forget`. The experiment README gives the build
     command.
2. For the workstation's NVMe SSD, Intel I225-V NIC and RTX 3070 Ti, ask
   two questions separately:
   - When can the old frame be released? Candidates are command
     completion, an IOMMU unmap with page invalidation followed by a
     finished `COMPLETION_WAIT`, or a function-level reset. For the second,
     see the AMD IOMMU specification rev. 3.05, §§2.4.1 and 2.4.4,
     summarized in the
     [isolation application note](research/isolation/application.md#what-r05-r06-and-r09-change).
     Record which workstation devices cache translations themselves and so
     also need their IOTLBs invalidated.
   - When can a queue or I/O address be reused? A device with queued work
     can issue DMA again if the same I/O address is remapped, so this
     needs device-specific evidence. The NVMe, PCIe and AMD IOMMU
     specifications do not define the I225-V's or the RTX 3070 Ti's
     queue-completion semantics. A device without an available reset or
     completion contract gets an unresolved verdict.

   Note which events Tembrafo must implement itself, since seL4 has no AMD
   IOMMU driver.
3. Compare native ownership with a driver VM for the same failure,
   including interrupt routing, ACPI and power management in the
   host-service inventory.

Verdict: for each ownership model and device, state whether it can establish
when the old frames may be released and when queues and I/O addresses may be
reused, or mark the device unresolved. Also state whether it can restore
unaffected clients, and what it leaves to trusted host code. Record results in
the experiment README and the isolation application note.

## Candidates for later steps

Ordered by the second 2026-12-03 evaluation. Each evaluation may reorder,
merge or drop them. Experiment candidates end with a proposed verdict. Before
the run, the owner confirms it and sets any threshold, as in the
[local-inference conditions](research/local-inference/application.md#three-conclusions-to-reach).

- **Boot a probe and measure isolation boundaries (R05, R06).** Boot a
  minimal Rust kernel in QEMU on the workstation with UEFI, serial output,
  paging and one interrupt. First check that QEMU runs with the Windows
  Hypervisor Platform, as the [lab inventory](environment.md) requires.
  Measure a call into another component in the same address space, a system
  call round trip, an address-space switch with and without PCID, and a
  message between two cores through shared memory—replacing RedLeaf's 2014
  Haswell, Asterinas's PCID-disabled single-core VM and Singularity's 2006
  Athlon baselines with local Ryzen 7 5800X3D numbers. Cross-check guest
  timings against native measurements. Keep the probe small and move it to
  the OS repository if it grows into a kernel. Verdict: state which boundaries are cheap enough to
  cross on every request and which only per batch. The result also feeds
  the owner's
  [decision on a wall-less application path](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first).
- **Capability-layer property test (R06, I06).** Implements the owner's
  [decision on kernel-core assurance](decision-log.md#2026-12-03---assure-the-kernel-core-with-safe-rust-and-tests-before-proof).
  Model capability derivation, revocation and untyped memory in a small Rust
  crate, distinguishing allocation past the watermark from whole-region
  reset, and property-test seL4-style integrity and authority confinement,
  as the seed's R06 experiment proposes. Verdict: state which invariants the type system
  enforces, which need runtime checks or tests, and whether the model
  justifies weighing selective proof.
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
