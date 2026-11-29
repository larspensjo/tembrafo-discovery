# Architectural Synthesis

## Application-specific policy and system-wide resource control

The Exokernel prototypes demonstrated application-level policies and exposed
difficulties preserving shared invariants, reclaiming memory, and making
system-wide decisions with limited visibility into resource use.
[Exokernel research findings](research/exokernel/research.md#published-findings-and-limitations)

An open design question is how much policy to delegate to applications while
preserving fairness and timely reclamation. Compare a default policy, a system
policy informed by application hints, and direct application control for each
resource. The historical file-cache experiments provide evidence that local
replacement and global allocation can coexist for a specific workload and
resource. The project's proposed comparison varies who makes eviction decisions
under the same memory pressure and competing workloads.
[Related research](research/exokernel/research.md#related-research-on-caching-and-reclamation) ·
[Proposed experiments](research/exokernel/application.md#proposed-experiments)

## Reclamation latency and regeneration cost

Discardable memory combines a declaration about the data with a system decision
about when to reclaim it. A regeneration estimate describes what the application
may pay if it needs the data again. Reclaim latency also depends on live access
and mapping teardown. Evaluate these costs separately to see whether decisions
that release memory quickly cause repeated regeneration or latency elsewhere.
[Reclaimable-memory candidate](research/exokernel/application.md#reclaimable-memory-and-regeneration-cost) ·
[Prior work on reclamation](research/exokernel/research.md#related-research-on-caching-and-reclamation)

## Resource validity under revocation

One candidate combination is application-managed device queues with Rust
interfaces that express buffer lifetimes. Whether the two fit together depends
on how the system accounts for queue resources and establishes that device
operations have stopped before buffers are reclaimed.
[Exokernel application candidates](research/exokernel/application.md#candidates-for-modern-evaluation)
