# Research handoff

Start with the first open step below when continuing the project. If the owner
names a topic, follow that topic in the [research backlog](research-backlog.md).
The [research workflow](research-workflow.md) explains where findings,
candidates, measurements, and decisions belong.

## Where things stand

The Exokernel notes cover the published prototypes and related work on caching,
reclamation, and direct I/O. The first local cache experiment is still open.
It tests a question that can be answered before choosing a kernel architecture:
when does an application need to choose what to evict, and when is a reuse hint
enough? [Evidence and rationale](synthesis.md#application-specific-policy-and-system-wide-resource-control)

The SSD storage investigation (R20–R22, I16) has a separate first experiment.
Replay a build workload to see whether grouping files that will be deleted
together reduces copying during cleaning. [Storage experiment](research/ssd-storage/application.md#first-experiment)

The GPU investigation (R23–R24, I02, I15) identified an RTX 3070 Ti on the
development PC. For a GPU session, use its stock Vulkan driver to test when an
image filter should move to the GPU and how that affects a competing renderer.
[Driver options](research/gpu/research.md#what-a-geforce-driver-needs-from-the-os) ·
[Placement experiment](research/gpu/application.md#first-experiment)

## Recommended next steps

1. **Run the cache-policy trace comparison (R01, I01).** Compare default LRU,
   manager-selected eviction with a reuse hint, and application-selected
   eviction. Give the last two policies the same information. Replay the same
   requests and per-client budgets for all three. Include a client that scans
   one-use data while reusing an index, plus a competing reader. Try a workload
   that suits LRU and one with stale hints. The deliverable is a reproducible
   replay with its command, workload, budgets, and a table of misses and bytes
   fetched for each client. Link the results from the
   [Exokernel application note](research/exokernel/application.md#proposed-experiments).
2. **Check what those misses cost on a shared device.** Use step 1 to select
   an informative workload for a timed run. Record device, software, cache
   conditions, and repetitions. Compare throughput and tail latency for each
   client. Cao's competing readers had similar I/O counts but different elapsed
   times, so trace counts alone leave the effect on the neighbor open. Record
   what the timed results change in the [policy comparison](synthesis.md#application-specific-policy-and-system-wide-resource-control).
   [Competing-reader measurements](research/exokernel/research.md#related-research-on-caching-and-reclamation)
3. **Investigate Barrelfish (R03) for the next literature session.** This can
   proceed independently of the experiment. Start with the original multikernel
   paper linked in the seed. Identify an operation the authors measured, the
   shared-state baseline, and the topology on which the result depended.
   Capture the evidence and limits in `research/barrelfish/research.md`. In
   `application.md` frame one question about coordinating resource allocation
   on the project's PC. [Barrelfish lead](research-backlog.md#research-leads) ·
   [Existing allocator question](research/exokernel/application.md#open-questions)

## Passing the work on

When a step finishes or the evidence changes its priority, link the result from
the relevant backlog entry and refresh this short list. Keep the measurements
in the experiment or topic note. Leave the next agent one concrete question it
can answer in a session.
