# Architectural Synthesis

## Application-specific policy and system-wide resource control

**Prioritize cache replacement as the first test of selective application
control.** The system can decide how much memory each client gets, while the
client supplies information about reuse or chooses which of its own entries
to release. A database scanning a table once may know that its index will be
useful again sooner than the scanned pages. Cao et al. demonstrated this
division of responsibility in an Ultrix file cache. It can be evaluated
independently of the project's eventual kernel architecture.
[File-cache evidence](research/exokernel/research.md#related-research-on-caching-and-reclamation)

**Keep a default library policy in the comparison.** Xok could run conventional
programs, and most operations in the C-FFS comparison performed similarly with
the file system on either side of the kernel boundary. Engler also reports that
missing default libraries led programmers to copy low-level code. Together these
findings favor a usable default with optional specialization. They leave open
where the default should run.
[Exokernel findings and implementation experience](research/exokernel/research.md#published-findings-and-limitations)

The first comparison should answer whether a reuse hint captures the benefit
of choosing the eviction victim directly. Measure progress for the application
and its neighbor. Cao's competing-reader result shows why a protected memory
budget alone is insufficient to isolate performance on a shared disk. If hints
match explicit eviction across the target workloads, favor hints for that
interface. A reproducible gap with the same budget and workload knowledge
would justify investigating more control.
[Competing-reader measurements](research/exokernel/research.md#related-research-on-caching-and-reclamation) ·
[Proposed experiments](research/exokernel/application.md#proposed-experiments)

## What applications know about storage lifetime

A compiler may read an intermediate file many times before deleting the
whole build directory. That file can be worth keeping in RAM and also worth
placing alongside other short-lived writes on SSD. Cache replacement (I01)
predicts the next read. SSD placement (I16) predicts when space can be reused.
Evaluate those hints independently. For placement, compare the application's
knowledge of a build boundary with what the file system can infer from past
updates. Both policies must preserve every live reference.
[Evidence from F2FS and CacheLib](research/ssd-storage/research.md) ·
[Proposed placement experiment](research/ssd-storage/application.md#first-experiment)

## Reclamation latency and regeneration cost

**Carry forward discard eligibility. Test the value of cost hints separately.**
Fuchsia demonstrates that a client can mark idle data as discardable and learn
on reacquisition that it must rebuild the contents. The project could adapt
Exokernel's visible revocation by letting a client identify disposable data
in advance. The system could then reclaim eligible memory even while the client
is unscheduled. The unresolved case is pressure while clients hold access guards.
Compare limits on pinned memory and a forced recovery path when a client stops
making progress.

A regeneration estimate predicts the cost of a future cache miss. Reclaim
latency includes the cost of ending access and tearing down mappings. Give
cost estimates more influence only if they reduce application stalls over
eligibility plus recency, including when estimates age or a competitor also
needs memory. Repeated rebuilding and the time until pages can be reassigned
are separate outcomes to measure.
[Reclaimable-memory candidate](research/exokernel/application.md#reclaimable-memory-and-regeneration-cost) ·
[Prior work on reclamation](research/exokernel/research.md#related-research-on-caching-and-reclamation)

## Resource validity under revocation

**Carry forward secure bindings for repeated operations on an allocated
resource.** Establish who may access a buffer or queue at setup, enforce that
scope on each use, and define when the resource can safely be reassigned. This
division could fit a busy network queue. Arrakis's echo benchmark also shows
where the benefit can disappear as application processing takes more of the
request time. Compare a protected direct queue with a managed, batched path
under the same load, including setup, contention, and teardown.
[Exokernel protection mechanisms](research/exokernel/research.md#problem-and-mechanism) ·
[Arrakis workload comparison](research/exokernel/research.md#related-research-on-direct-io)

Rust handles are a candidate for expressing when a client may submit work.
Safe reuse also requires evidence that outstanding device operations have
finished or been cancelled and that the old client can no longer submit work.
Treat direct storage queues as a separate question. The Arrakis storage
prototype had different hardware protection and queueing capabilities from
its network interface.
[Application candidates](research/exokernel/application.md#candidates-for-modern-evaluation) ·
[Arrakis hardware conditions](research/exokernel/research.md#related-research-on-direct-io)

## GPU ownership and task placement

A runtime can use application knowledge of equivalent CPU and GPU functions
and of where the next task will consume the data. That choice can be tested
on the stock GeForce driver before Tembrafo chooses how to drive the card.
There is a dependency in the other direction. If Tembrafo is to protect a
renderer from a background compute job, both submission paths must reach a
component able to account for work and enforce a limit. With a host-owned
GPU, the host also controls submissions from outside Tembrafo. PTask's
cooperative prototype illustrates the gap when a client can bypass the
scheduler. Driver ownership and the placement of that enforcement point
remain open. Measure frame time alongside compute latency to judge whether
system-wide scheduling is worth pursuing.
[Published CPU/GPU studies](research/gpu/research.md#prior-work-on-placing-and-sharing-computation) ·
[Tembrafo placement experiment](research/gpu/application.md#first-experiment)

## Lower-priority Exokernel ideas

- **Raw kernel layouts as a general application interface.** Xok exposed useful
  state this way, at the cost of coupling clients to internal representations.
  Try a narrow interface for the information a policy needs, such as memory
  pressure or discard status. Revisit direct exposure if retrieving a specific
  observation is a measured bottleneck.
  [Xok implementation experience](research/exokernel/research.md#published-findings-and-limitations)
- **Writable global tables shared by independent libraries.** A conventional
  interface can still require protection across processes. ExOS approximated
  the cost of protecting some table updates by inserting system calls. For a
  shared cache registry, consider a trusted owner that validates updates while
  clients choose local policy. Revisit shared writes only with a way to enforce
  the same cross-client invariants and a measured benefit.
  [ExOS shared-state limitations](research/exokernel/research.md#published-findings-and-limitations)
- **Per-application paging machinery and downloaded interrupt handlers as
  defaults.** Aegis had to keep translation handlers runnable during faults.
  On Xok the hardware handled page-table walks, and the authors questioned the
  savings from downloading interrupt handlers on that platform. Revisit either
  mechanism for a workload whose fault handling or event delivery dominates
  end-to-end time and whose recovery behavior can be tested.
  [Aegis and Xok experience](research/exokernel/research.md#published-findings-and-limitations)
- **Choosing a whole kernel architecture from peak speedups.** Cheetah combined
  specialized networking and file layout, and its benchmark omitted XN disk
  protection. The C-FFS and competing-reader comparisons give better guidance
  about individual policy choices. Defer an architecture choice until candidates
  can be compared with equivalent protection and ordinary as well as specialized
  workloads.
  [Benchmark conditions](research/exokernel/research.md#published-findings-and-limitations)
