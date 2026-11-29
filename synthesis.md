# Architectural Synthesis

## Application-specific policy and system-wide resource control

The Exokernel prototypes demonstrated application-level policies and exposed
difficulties preserving shared invariants, reclaiming memory, and making
system-wide decisions with limited visibility into resource use.
[Exokernel research findings](research/exokernel/research.md#published-findings-and-limitations)

An open design question is how much policy to delegate to applications while
preserving fairness and timely reclamation. When comparing candidates, examine
which decisions applications can make, what information the system-wide
allocator needs, and how it can reclaim resources under contention. The proposed
cache experiment compares a general-purpose policy with one that uses
application hints under a shrinking budget and with a competing workload.
[Exokernel open questions](research/exokernel/application.md#open-questions)

One candidate combination is application-managed device queues with Rust
interfaces that express buffer lifetimes. Whether the two fit together depends
on how the system accounts for queue resources and establishes that device
operations have stopped before buffers are reclaimed.
[Exokernel application candidates](research/exokernel/application.md#candidates-for-modern-evaluation)
