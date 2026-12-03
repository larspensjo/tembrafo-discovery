# Research handoff

Start with the first open step below when continuing the project. If the owner
names a topic, follow that topic in the [research backlog](research-backlog.md).
The [research workflow](research-workflow.md) explains where findings,
candidates, measurements, and decisions belong.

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
development PC and compared ways to drive it. Step 5 tests placement on its
stock Vulkan driver.
[Driver options](research/gpu/research.md#what-a-geforce-driver-needs-from-the-os)

## Recommended next steps

Steps 1–5 end with a proposed verdict. Before the run, the owner confirms it
and sets any threshold, as in the
[local-inference conditions](research/local-inference/application.md#three-conclusions-to-reach).

1. **Extend the cache replay (R01, I01).** Give the manager the option to bypass
   admission on the existing one-pass bit. Compare identical actions before
   adding hints. Test releasing a one-pass page after a hit separately from
   bypassing admission on a miss. Capture a build with semantic hints
   available at access time. Vary the budget for every workload, since the
   synthetic scan separates the policies only at four slots. Report foreground
   and background progress separately. The current real ZIP trace supplies a
   baseline without semantic annotations. Verdict: if bypass in the manager
   matches explicit control across budgets on the captured build, favor hints
   for this interface. A reproducible gap at the same budget and knowledge
   justifies more control.
   [Comparison rule](synthesis.md#application-specific-policy-and-system-wide-resource-control)
2. **Check what those misses cost on a shared device.** Use step 1 to select
   an informative workload for a timed run. Record device, software, cache
   conditions, and repetitions. Compare throughput and tail latency for each
   client. Cao's competing readers had similar I/O counts but different elapsed
   times, so trace counts alone leave the effect on the neighbor open. Record
   what the timed results change in the [policy comparison](synthesis.md#application-specific-policy-and-system-wide-resource-control).
   Verdict: if the neighbor's tail latency changes by more than the owner's
   threshold while its miss count stays the same, memory budgets alone do not
   isolate clients and device arbitration joins the comparison.
   [Competing-reader measurements](research/exokernel/research.md#related-research-on-caching-and-reclamation)
3. **Study driver containment and recovery (I15, R08).** Compare native and
   VM ownership when a driver fails with DMA outstanding. Include interrupt
   routing, ACPI and power management in the inventory of host services.
   First extend the [revocation model](experiments/revocation/README.md) with
   its candidate fixes for the two gaps it accepts. The earlier review's
   literature leads were never committed. Start instead from RedLeaf in the
   [seed](sources/OS-Research-Seed.md#4-research-map-safety-isolation-and-evolvability)
   and the driver-VM and recovery evidence in the
   [GPU driver inventory](research/gpu/research.md#how-much-driver-does-one-operation-need).
   Verdict: for each ownership model, state whether it can establish that DMA
   has stopped and restore unaffected clients, and what it leaves to trusted
   host code.
4. **Study isolation foundations (R05–R10).** The synthesis ranks this
   question first, and the security session covers it only as a map. Answer
   the [questions left to R05–R10](research/security/application.md#questions-left-to-r05r10)
   from the original papers. For each system, record which guarantees come
   from language, verification or hardware, and what each assumes about
   drivers and DMA. Verdict: for each component class in step 3's inventory,
   state whether it needs language isolation, hardware isolation or both, and
   which evidence would change that.
   [Open question](synthesis.md#open-architectural-questions)
5. **Run the GPU placement experiment (I02, R23, R24).** Follow the
   [placement experiment](research/gpu/application.md#first-experiment) on the
   stock Windows driver. Build the renderer harness so that step 8's
   experiment can reuse it. Verdict: a calibrated placement rule that beats
   both fixed policies on the held-out sequence supports a task model with
   placement. If placement pushes the renderer's frame time past the owner's
   threshold under every admission limit tried, system-wide GPU scheduling
   becomes a precondition.
6. **Investigate Barrelfish (R03) in a subsequent literature session.** This can
   proceed independently of the experiment. Start with the original multikernel
   paper linked in the seed. Identify an operation the authors measured, the
   shared-state baseline, and the topology on which the result depended.
   Capture the evidence and limits in `research/barrelfish/research.md`. In
   `application.md` frame one question about coordinating resource allocation
   on the project's PC. [Barrelfish lead](research-backlog.md#research-leads) ·
   [Existing allocator question](research/exokernel/application.md#open-questions)
7. **Research security against hostile applications (R25–R32, I17–I19).**
   Verify the leads and write `research/security/research.md`. Go deep only on
   the five angles inside the threat model, and frame the threat-model
   question for the synthesis.
   [Scope, questions and leads](research/security/application.md)
8. **Research local inference (R33–R37, I20) after step 7.** Decide whether
   the OS gains anything from understanding local models. Reach the three
   conclusions on GPU arbitration, the value of a shared service, and whether
   that service needs new OS mechanisms. Running it after step 7 lets it link
   the security findings instead of repeating them. Its proposed experiment
   waits for step 5's renderer harness.
   [Scope, conditions and leads](research/local-inference/application.md)

## Parked

- **SSD segment-cleaning replay (R20–R22, I16).** Designed and
  self-contained, but outside the isolation and device-ownership questions
  the synthesis prioritizes. Run it when the owner names storage. Replay a
  build workload to see whether grouping files that will be deleted together
  reduces copying during cleaning.
  [Storage experiment](research/ssd-storage/application.md#first-experiment)

## Passing the work on

When a step finishes or the evidence changes its priority, link the result from
the relevant backlog entry and refresh this short list. Keep the measurements
in the experiment or topic note. Leave the next agent one concrete question it
can answer in a session.
