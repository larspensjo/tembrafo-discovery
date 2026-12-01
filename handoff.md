# Research handoff

Start with the first open step below when continuing the project. If the owner
names a topic, follow that topic in the [research backlog](research-backlog.md).
The [research workflow](research-workflow.md) explains where findings,
candidates, measurements, and decisions belong.

## Where things stand

The [decision log](decision-log.md) records the workstation scenario,
threat model and compatibility scope. See the [lab inventory](environment.md)
before interpreting guest results as physical-device measurements.

The [cache replay](experiments/cache-replay/README.md) and [Rust revocation
model](experiments/revocation/README.md) have run. The replay isolates an
admission-policy difference. The Rust compiler catches two CPU-side mistakes,
while safe device-buffer reuse still depends on runtime completion.

The SSD storage investigation (R20–R22, I16) has a separate first experiment.
Replay a build workload to see whether grouping files that will be deleted
together reduces copying during cleaning. [Storage experiment](research/ssd-storage/application.md#first-experiment)

The GPU investigation (R23–R24, I02, I15) identified an RTX 3070 Ti on the
development PC. For a GPU session, use its stock Vulkan driver to test when an
image filter should move to the GPU and how that affects a competing renderer.
[Driver options](research/gpu/research.md#what-a-geforce-driver-needs-from-the-os) ·
[Placement experiment](research/gpu/application.md#first-experiment)

## Recommended next steps

1. **Extend the cache replay (R01, I01).** Give the manager the option to bypass
   admission on the existing one-pass bit. Compare identical actions before
   adding hints. Capture a build with semantic hints available at access time.
   Vary the budget and report foreground and background progress separately.
   The current real ZIP trace supplies a baseline without semantic annotations.
2. **Check what those misses cost on a shared device.** Use step 1 to select
   an informative workload for a timed run. Record device, software, cache
   conditions, and repetitions. Compare throughput and tail latency for each
   client. Cao's competing readers had similar I/O counts but different elapsed
   times, so trace counts alone leave the effect on the neighbor open. Record
   what the timed results change in the [policy comparison](synthesis.md#application-specific-policy-and-system-wide-resource-control).
   [Competing-reader measurements](research/exokernel/research.md#related-research-on-caching-and-reclamation)
3. **Study driver containment and recovery (I15, R08).** Compare native and
   VM ownership when a driver fails with DMA outstanding. Include interrupt
   routing, ACPI and power management in the inventory of host services.
   Start with the [review's literature leads](reviews/2026-11-30-project-review.md#f9-literature-gaps-unverified-leads).
4. **Investigate Barrelfish (R03) in a subsequent literature session.** This can
   proceed independently of the experiment. Start with the original multikernel
   paper linked in the seed. Identify an operation the authors measured, the
   shared-state baseline, and the topology on which the result depended.
   Capture the evidence and limits in `research/barrelfish/research.md`. In
   `application.md` frame one question about coordinating resource allocation
   on the project's PC. [Barrelfish lead](research-backlog.md#research-leads) ·
   [Existing allocator question](research/exokernel/application.md#open-questions)
5. **Research security against hostile applications (R25–R32, I17–I19).**
   Verify the leads and write `research/security/research.md`. Go deep only on
   the five angles inside the threat model, and frame the threat-model
   question for the synthesis.
   [Scope, questions and leads](research/security/application.md)
6. **Research local inference (R33–R37, I20) after step 5.** Decide whether
   the OS gains anything from understanding local models. Reach the three
   conclusions on GPU arbitration, the value of a shared service, and whether
   that service needs new OS mechanisms. Running it after step 5 lets it link
   the security findings instead of repeating them.
   [Scope, conditions and leads](research/local-inference/application.md)

## Passing the work on

When a step finishes or the evidence changes its priority, link the result from
the relevant backlog entry and refresh this short list. Keep the measurements
in the experiment or topic note. Leave the next agent one concrete question it
can answer in a session.
