# Architectural synthesis

## Decisions

The [decision log](decision-log.md) records settled commitments. So far these
are the owner's working assumptions about workload, threat model, compatibility
scope and non-goals, and three accepted decisions. The kernel core relies on safe
Rust and tested permission rules, with proof decided later. Every application
can run behind hardware walls first, and a locally compiled, wall-less path
for selected apps is decided later. Since 2026-12-06, maximum performance
for the owner's selected apps is a research priority. It is measured on
games and 3D rendering, local AI inference, and builds, and pursued
through the wall-less path and other mechanisms such as memory allocation
([working assumption](decision-log.md#2026-12-06---maximum-performance-for-selected-apps-is-a-research-priority)).
Unless R25 finds a mitigation whose cost the owner accepts, speculative
leaks among wall-less apps are an accepted weakness
([decision](decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness)).
All other design
recommendations below, including their research priorities, have **proposed**
status. This note holds the evidence and the comparisons, and the log links to
them.

## Open architectural questions

| Question | Evidence needed |
| --- | --- |
| Which components need language isolation, hardware isolation or both? | R05–R10 are covered in [isolation findings](research/isolation/research.md) and [candidates](research/isolation/application.md). Bound hostile apps and recover outstanding resources after driver failure. The per-component verdict awaits the workstation boundary probe and R25. |
| Who owns physical devices? | I15. Compare guest, driver VM and native approaches on DMA containment, reset and porting effort. |
| Which compatibility belongs in a library or VM? | I12, R17, R19. Identify a workload that requires foreign OS semantics. |
| When should calls give way to shared queues? | I03, R16. Compare batching, cancellation and latency under load. |
| How should programs name durable data? | I05, R11, R22. Compare paths and persistent references across crash and upgrade. |
| Where should policy execute? | R01, R15, R18. Compare a library, service and kernel under equal budgets and stalled clients. |
| Should the threat model widen to malicious devices, firmware or the build chain? | R27, R32, I15. Weigh DMA and supply-chain attacks against keeping a host OS in the trusted base. [Security note](research/security/application.md#should-the-threat-model-widen) |

Prioritize work toward maximum performance for selected apps, as the owner
set on 2026-12-06. Within it, the boundary probe and R25 come first,
because together they decide the wall-less path. Isolation and device
ownership stay high because both constrain hardware sharing. Move a choice into specification when evidence supports it or the
owner records a working assumption and a test for revisiting it.
[Research backlog](research-backlog.md)

## Application knowledge and shared budgets

**Proposed principle.** Applications can disclose reuse, discard eligibility,
write lifetime or eligible processors while the system arbitrates resources.
Compare defaults, increasingly expressive hints and explicit control. Hold
application knowledge and budgets fixed. Measure the value of each extra hint,
the cost of stale or inflated hints, foreground stalls and neighboring progress.
Account for who pays to copy or rebuild data. Use captured workloads alongside
constructed traces. [Levels of control](research/exokernel/application.md#levels-of-resource-control)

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

In the first replay a one-pass hint yielded 67 misses when every page had to
enter the cache and 36 when the caller could bypass admission. A manager could
implement bypass from the same bit. Both figures depend on a four-slot budget
that just fits the index. With fewer or more slots the hint changed nothing.
Test that policy across budgets before interpreting the gap as evidence for
application-controlled eviction. Shared-device timing remains open.
[Replay results](experiments/cache-replay/README.md)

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

The [Rust revocation model](experiments/revocation/README.md) rejects a live
CPU borrow across discard and a completion token consumed twice. It accepts
dropping a region with a request outstanding and delivering a completion to
the wrong region, so its handles do not yet tie a device request to its
buffer. The model still needs a trusted runtime event before recycling a
device buffer. Driver reset must supply corresponding evidence when
completion is lost. RedLeaf's `RRef` move semantics show how to stop
client-side `drop_in_flight`, while its NVMe `RRef` path illustrates
`wrong_region` by matching completions by queue position rather than
device-reported command ID, and RedLeaf's `drop_domain()` and Asterinas's
unimplemented IOTLB flush show why hardware quiescence still gates frame
reuse. seL4 and CHERI suggest two fixes to test: record outstanding
requests and device mappings as children of a region and allow reuse only
when it has none, as seL4 does for untyped memory, and tag completions with
the region's index and generation. CHERI's revoker also cancels
asynchronous I/O on revoked memory, so every revocation needs an inventory
of the queues and devices that may still hold a reference.
[Isolation bearing on revocation](research/isolation/application.md#bearing-on-the-revocation-model)

The [containment model](experiments/revocation/README.md#containment-extension-i15-r08)
tested both fixes on 2026-12-04, and they close both gaps in the model with
one refinement. Only the removal of a device mapping, through IOMMU
invalidation and a finished `COMPLETION_WAIT`, releases a frame. Completions
and resets only free keys, queues and I/O addresses. A completion must match
the device's key, a generation in the command identifier and the current
epoch of its completion ring. A key is reusable only once no older
completion carrying it can arrive. A deleted submission queue's keys become
reusable only once its completion ring has been drained or replaced. The
remaining risk is a failed driver that reports an unfinished command as
complete. Trusted code must read completions from a ring the driver cannot
write. Otherwise every I/O address the driver's commands may name stays
quarantined from submission until a documented reset. A review of the same
day found further model gaps, which the next step is to close.
[Driver containment and recovery](research/isolation/application.md#driver-containment-and-recovery-i15-r08)

## Isolation boundaries and the unsafe core

**Proposed boundary split (R05–R10).** The three Rust systems separate
three isolation concerns that Tembrafo can evaluate independently, and
Singularity, seL4 and CHERI test each of them
([isolation findings](research/isolation/research.md) ·
[candidates](research/isolation/application.md) ·
[what R05, R06 and R09 change](research/isolation/application.md#what-r05-r06-and-r09-change)):

- **Kernel memory-safety core (`OSTD` pattern).** Confining `unsafe` to a
  small framework moves `CVE-2025-68260`-style `unsafe` invariants into the
  audited core, provided externally modifiable memory (user-mapped or DMA)
  uses copy-based untyped interfaces rather than Rust `&T`/`&mut T`
  references. Copy-based reads do not by themselves prevent double-fetch
  TOCTOU or stale VMA lookups (`CVE-2026-43433`, `CVE-2026-43434`), so
  privileged services must validate mapping ownership and parse from
  kernel-private copies. Safe policy injection lets complex policies
  (schedulers, allocators, and Tembrafo's I01/I13/I10 candidates) evolve
  outside the unsafe TCB while a small mechanism checks safety invariants.
  seL4's proof experience shows the limit: a type-safe language covers part
  of the memory and typing invariants, while the authority invariants that
  took most proof effort remain. Test seL4's integrity and
  authority-confinement properties against the capability layer before
  weighing selective proof
  ([accepted](decision-log.md#2026-12-03---assure-the-kernel-core-with-safe-rust-and-tests-before-proof)).
  A model bore this out on 2026-12-06. The compiler enforced none of its
  19 authority and containment rules. Random operation sequences found no
  violation and caught 26 of the 28 rule mutants tried
  ([verdict](research/isolation/application.md#capability-layer-property-test-r06-i06-i15)).
- **Hostile applications.** Hardware address spaces remain the leading
  candidate on threat-model grounds—untrusted binaries, unsafe or foreign
  code, and denial of service inside the kernel address space. Singularity
  isolated programs by language only because every program arrived as
  verifiable bytecode that the OS compiled and whose compiler and runtime it
  trusted, and it still added MMU domains for defence in depth. Language
  isolation therefore needs a checked format, not arbitrary binaries; its
  safety rests on the format's verifier, not on where compilation runs
  ([language-only alternative](research/isolation/application.md#what-r05-r06-and-r09-change)).
  Its 2006 cost figures await local boundary measurements, and R25 remains
  open. The owner
  [accepted](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)
  hardware walls for every application first, with a locally compiled,
  wall-less path for selected apps decided after those measurements.
- **Faulty drivers with DMA.** Native driver containment requires per-device
  IOMMU domains and synchronous IOTLB invalidation or device reset before
  reclaiming memory; comparing that against driver VMs belongs to I15. None
  of the six systems makes DMA safe: Singularity left it unprotected,
  seL4's proofs assume it away, its device-translation support (Intel VT-d
  on x86, SMMUv2 on Arm) is unverified, and it has no AMD IOMMU driver, and
  CHERI still needs an IOMMU. On the AMD workstation the
  IOMMU code will be Tembrafo's own trusted code unless a host OS keeps
  ownership of the IOMMU. The driver containment step of 2026-12-04 found
  that frame release needs no device evidence once ATS is disabled, while
  queue and I/O address reuse does. Public evidence settles reuse for the
  NVMe SSD only, and replay there only for retry-safe commands. The I225-V
  and the RTX 3070 Ti stay unresolved under native ownership and in a
  driver VM alike. An adapter-wide GPU reset loses every client's device,
  and whether narrower GPU failures spare other clients is unresolved.
  Independent recovery also assumes each device is alone in its IOMMU
  group, which is unobserved. A driver VM adds driver reuse and copy
  isolation of client frames, at the cost of a hypervisor, but no stronger
  recovery guarantee.
  [Containment verdict](research/isolation/application.md#driver-containment-and-recovery-i15-r08)

## GPU ownership and task placement

A runtime can use application knowledge of equivalent CPU and GPU functions
and of where the next task will consume the data. That choice can be tested
on the stock GeForce driver before Tembrafo chooses how to drive the card.
A caller can read or change a tagged Rust slice function's output on return,
so that call's GPU cost includes making the result visible to the CPU. A task
graph that owns the intermediate buffer across stages can postpone a transfer
until a CPU consumer needs it. Compare both contracts on the same filter chain.
[Tagged slice proposal](research/gpu/application.md#tagged-rust-slice-functions)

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
