# Research backlog

The [original research seed](sources/OS-Research-Seed.md) preserves the discussion
that produced these questions. Its R identifiers refer to systems to study and
its I identifiers refer to project ideas to test. Links to topic notes show
where work has begun. Use the [handoff](handoff.md) to choose the next session.

## Research leads

| ID | System | Question to investigate | Starting point |
| --- | --- | --- | --- |
| R01 | Exokernel | How much control over cache replacement does an application need? | [Research note](research/exokernel/research.md) and [proposed experiments](research/exokernel/application.md#proposed-experiments) |
| R02 | Arrakis | Which NIC or storage queues on an ordinary PC can be assigned to a client and safely reclaimed? | Partial coverage in [direct I/O findings](research/exokernel/research.md#related-research-on-direct-io) |
| R03 | Barrelfish | For which operations and machine topologies does coordinating per-core state by message passing pay off? | [Seed §3][architectures] and [allocator question](research/exokernel/application.md#open-questions) |
| R04 | MirageOS | What does linking OS services into each application gain, and what does it cost when services are shared or updated? | [Seed §3][architectures] |
| R05 | Singularity | Which isolation guarantees depend on language restrictions and communication contracts? | [Seed §4][isolation] |
| R06 | seL4 | Which authority guarantees does the verification establish, and which assumptions does it leave to hardware and surrounding software? | [Seed §4][isolation] |
| R07 | Theseus | What state and outstanding references must a component account for before it can be replaced? | [Seed §4][isolation] |
| R08 | RedLeaf | What can be recovered after a driver fails with requests still in flight? | [Seed §4][isolation] |
| R09 | CHERI | Which bounds and permission guarantees depend on hardware capabilities, and what does revocation require? | [Seed §4][isolation] |
| R10 | Asterinas | Which hardware invariants can a small unsafe framework enforce for kernel services written in safe Rust? | [Seed §4][isolation] |
| R11 | Twizzler | Which benefits of persistent object references survive when storage is ordinary RAM backed by an SSD? | [Seed §5][hardware] |
| R12 | LegoOS | At what interconnect costs does pooling disaggregated resources help, and which lessons transfer to one PC? | [Seed §5][hardware] |
| R13 | Shenango | When does dynamic core allocation improve burst latency enough to justify moving work? | [Seed §6][scheduling] |
| R14 | Caladan | Which measurements distinguish contention from a workload change quickly enough for a scheduler to act? | [Seed §6][scheduling] |
| R15 | ghOSt | What preserves fairness and progress when a userspace scheduler stalls? | [Seed §6][scheduling] |
| R16 | Demikernel | What buffer ownership, completion, and cancellation semantics can different I/O backends support efficiently? | [Seed §6][scheduling] |
| R17 | Junction | Which Linux semantics account for most of the cost of running existing applications? | [Seed §6][scheduling] |
| R18 | Linux sched_ext | How do scheduling constraints and fallback affect the policies a developer can safely try? | [Seed §6][scheduling] |
| R19 | Flux | Which Linux semantics can a libOS retain while reducing runtime overhead? | Tian et al. report near-Junction Memcached throughput under a 100 µs p99 target after changing scheduling, interrupt delivery and syscall paths. [SOSP 2026, pp. 499–515](https://doi.org/10.1145/3830418.3843881) |
| R20 | F2FS | When does grouping writes by lifetime reduce the cost of cleaning on a block SSD? | [SSD file-system findings](research/ssd-storage/research.md) |
| R21 | NVMe Flexible Data Placement and Zoned Namespaces | How much does it help to communicate placement to the SSD, and what changes when the host must reclaim whole zones? | [FDP and ZNS comparisons](research/ssd-storage/research.md) |
| R22 | TxFS | Which application updates benefit from one durable commit spanning multiple files? | [Transaction findings](research/ssd-storage/research.md#publishing-related-files-together) |
| R23 | StarPU | When does choosing a task's CPU or GPU implementation pay for scheduling and moving its inputs and outputs? | [Placement studies](research/gpu/research.md#prior-work-on-placing-and-sharing-computation) |
| R24 | PTask | What GPU work must an OS see and control to share a card fairly between applications? | [Dataflow and scheduling findings](research/gpu/research.md#prior-work-on-placing-and-sharing-computation) |

The *Seoul Report on Systems Research* summarizes the October 2025 SIGOPS workshop. It provides community perspectives on hardware specialization, AI and infrastructure. [SIGOPS report](https://www.sigops.org/2026/the-seoul-report-on-systems-research/)
[Seed §11](sources/OS-Research-Seed.md#11-suggested-reading-and-iteration-order)

## Project ideas

Each question below can be investigated independently. The seed gives the
original proposals for I01–I15. [Seed §7](sources/OS-Research-Seed.md#7-candidate-ideas-to-investigate-independently)

| ID | Idea | Question to test |
| --- | --- | --- |
| I01 | Application-defined abstractions | When do default policies, application hints, and direct control produce different outcomes under the same resource budget? [Cache policy comparison](research/exokernel/application.md#proposed-experiments) |
| I02 | Task-graph execution | How can a scheduler handle new dependencies, preemption, and deadlines across CPUs and accelerators? [CPU/GPU task model and placement experiment](research/gpu/application.md#a-cpugpu-task-model) |
| I03 | Asynchronous-first OS | What ordering, cancellation, and backpressure guarantees do shared command queues need? |
| I04 | Zero-copy communication | When does transferring buffer ownership save enough copying to justify coordinating lifetimes and DMA? [Queue and buffer candidates](research/exokernel/application.md#candidates-for-modern-evaluation) |
| I05 | Persistent objects | How would references, permissions, and schemas survive a crash or an upgrade? |
| I06 | Capability-based security | How can a client delegate limited authority, and how can the system revoke it? |
| I07 | Hot-swappable components | What must happen to live state and outstanding requests during replacement? |
| I08 | Transactional OS state | What can rollback promise once a device or a peer has observed an operation? |
| I09 | Hardware-aware compilation | Can hardware specialization preserve portability, reproducible builds, and safe upgrades? |
| I10 | Intent-based allocation | How should the allocator arbitrate conflicting latency, throughput, or energy objectives? |
| I11 | Adaptive resource management | How do delayed or inaccurate measurements affect policy stability and overhead? |
| I12 | Compatibility as a library | Which semantics must be shared across clients to support existing software? [Library compatibility candidate](research/exokernel/application.md#candidates-for-modern-evaluation) |
| I13 | Application-declared reclaimability | Can advance declarations avoid a reclaim callback? Once eligibility is known, do regeneration-cost estimates reduce stalls? [Owner's original proposal](sources/OS-Research-Seed.md#8-expanded-original-idea-application-declared-reclaimable-memory-i13) and [current candidate](research/exokernel/application.md#reclaimable-memory-and-regeneration-cost) |
| I14 | AI-assisted specialization | How does assistance change the effort to implement, verify, and maintain a specialized policy? [Existing hypothesis](research/exokernel/application.md#levels-of-resource-control) |
| I15 | Driver portability and reuse | Which approaches to driver reuse cover the target PC's devices, and at what isolation and maintenance cost? [GeForce and Vulkan candidates](research/gpu/application.md#reusing-a-vulkan-implementation) |
| I16 | Lifetime-aware SSD placement | Can an application's knowledge of which writes will expire together improve on placement inferred from update history? [Candidate and first experiment](research/ssd-storage/application.md#first-experiment) |

[architectures]: sources/OS-Research-Seed.md#3-research-map-alternative-os-architectures
[isolation]: sources/OS-Research-Seed.md#4-research-map-safety-isolation-and-evolvability
[hardware]: sources/OS-Research-Seed.md#5-research-map-data-memory-and-hardware
[scheduling]: sources/OS-Research-Seed.md#6-research-map-scheduling-execution-and-io
