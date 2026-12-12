# Research backlog

The [original research seed](sources/OS-Research-Seed.md) preserves the discussion
that produced R01–R19 and I01–I15. Later sessions added R20–R39 and I16–I21.
R identifiers refer to systems to study and I identifiers refer to project
ideas to test. Links to topic notes and experiments show where work has begun.
Use the [handoff](handoff.md) to choose the next session.

## Research leads

| ID | System | Question to investigate | Starting point |
| --- | --- | --- | --- |
| R01 | Exokernel | How much control over cache replacement does an application need? | [Research note](research/exokernel/research.md) and [proposed experiments](research/exokernel/application.md#proposed-experiments) |
| R02 | Arrakis | Which NIC or storage queues on an ordinary PC can be assigned to a client and safely reclaimed? | Partial coverage in [direct I/O findings](research/exokernel/research.md#related-research-on-direct-io) |
| R03 | Barrelfish | For which operations and machine topologies does coordinating per-core state by message passing pay off? | [Seed §3][architectures] and [allocator question](research/exokernel/application.md#open-questions) |
| R04 | MirageOS | What does linking OS services into each application gain, and what does it cost when services are shared or updated? | [Seed §3][architectures] |
| R05 | Singularity | Which isolation guarantees depend on language restrictions and communication contracts? | [Singularity findings](research/isolation/singularity.md), [isolation candidates](research/isolation/application.md#what-r05-r06-and-r09-change) and [boundary probe verdict](research/isolation/application.md#boundary-probe-r05-r06) |
| R06 | seL4 | Which authority guarantees does the verification establish, and which assumptions does it leave to hardware and surrounding software? | [seL4 findings](research/isolation/sel4.md), [isolation candidates](research/isolation/application.md#what-r05-r06-and-r09-change), [capability model](experiments/capability-model/README.md), [property-test verdict](research/isolation/application.md#capability-layer-property-test-r06-i06-i15) and [boundary probe verdict](research/isolation/application.md#boundary-probe-r05-r06) |
| R07 | Theseus | What state and outstanding references must a component account for before it can be replaced? | [Theseus findings](research/isolation/research.md#theseus-r07) and [isolation candidates](research/isolation/application.md) |
| R08 | RedLeaf | What can be recovered after a driver fails with requests still in flight? | [RedLeaf findings](research/isolation/research.md#redleaf-r08), [revocation bearing](research/isolation/application.md#bearing-on-the-revocation-model), [revocation model](experiments/revocation/README.md) and [containment verdict](research/isolation/application.md#driver-containment-and-recovery-i15-r08) |
| R09 | CHERI | Which bounds and permission guarantees depend on hardware capabilities, and what does revocation require? | [CHERI and memory-tagging findings](research/isolation/cheri.md) and [isolation candidates](research/isolation/application.md#what-r05-r06-and-r09-change) |
| R10 | Asterinas | Which hardware invariants can a small unsafe framework enforce for kernel services written in safe Rust? | [Asterinas findings](research/isolation/research.md#asterinas-r10), [Linux Rust CVEs](research/isolation/research.md#rust-cves-in-linux) and [isolation candidates](research/isolation/application.md) |
| R11 | Twizzler | Which benefits of persistent object references survive when storage is ordinary RAM backed by an SSD? | [Seed §5][hardware] |
| R12 | LegoOS | At what interconnect costs does pooling disaggregated resources help, and which lessons transfer to one PC? | [Seed §5][hardware] |
| R13 | Shenango | When does dynamic core allocation improve burst latency enough to justify moving work? | [Seed §6][scheduling] · [Core-use angle](research/core-use/application.md) |
| R14 | Caladan | Which measurements distinguish contention from a workload change quickly enough for a scheduler to act? | [Seed §6][scheduling] · [Core-use angle](research/core-use/application.md) |
| R15 | ghOSt | What preserves fairness and progress when a userspace scheduler stalls? | [Seed §6][scheduling] · [Core-use angle](research/core-use/application.md) |
| R16 | Demikernel | What buffer ownership, completion, and cancellation semantics can different I/O backends support efficiently? | [Seed §6][scheduling] · [Core-use angle](research/core-use/application.md) · [Brief polling](research/workstation-performance/application.md#brief-polling-between-requests) |
| R17 | Junction | Which Linux semantics account for most of the cost of running existing applications? | [Seed §6][scheduling] · [Core-use angle](research/core-use/application.md) |
| R18 | Linux sched_ext | How do scheduling constraints and fallback affect the policies a developer can safely try? | [Seed §6][scheduling] · [Core-use angle](research/core-use/application.md) |
| R19 | Flux | Which Linux semantics can a libOS retain while reducing runtime overhead? | [Seed §6][scheduling] and [SOSP 2026 paper](https://doi.org/10.1145/3830418.3843881) |
| R20 | F2FS | When does grouping writes by lifetime reduce the cost of cleaning on a block SSD? | [SSD file-system findings](research/ssd-storage/research.md) |
| R21 | NVMe Flexible Data Placement and Zoned Namespaces | How much does it help to communicate placement to the SSD, and what changes when the host must reclaim whole zones? | [FDP and ZNS comparisons](research/ssd-storage/research.md) |
| R22 | TxFS | Which application updates benefit from one durable commit spanning multiple files? | [Transaction findings](research/ssd-storage/research.md#publishing-related-files-together) |
| R23 | StarPU | When does choosing a task's CPU or GPU implementation pay for scheduling and moving its inputs and outputs? | [Placement studies](research/gpu/research.md#prior-work-on-placing-and-sharing-computation) |
| R24 | PTask | What GPU work must an OS see and control to share a card fairly between applications? | [Dataflow and scheduling findings](research/gpu/research.md#prior-work-on-placing-and-sharing-computation) |
| R25 | seL4 time protection | Which shared-hardware channels can an OS close by partitioning and flushing, and what does it cost on a switch? | [Shared-hardware questions](research/security/application.md#questions-for-the-deep-angles), [findings](research/security/research.md#what-partitioning-and-flushing-can-close-r25), [verdict](research/security/application.md#shared-hardware-leaks-on-the-workstation-r25-r26-i19); mitigation costs [in the guest](research/security/application.md#mitigation-verdict-guest) |
| R26 | GPU leftover memory (LeftoverLocals) | What must a GPU driver or OS clear or partition between clients, and who can enforce it? | [Shared-hardware questions](research/security/application.md#questions-for-the-deep-angles), [findings](research/security/research.md#gpu-leaks-between-clients-r26) and [verdict](research/security/application.md#gpu-between-clients-r26) |
| R27 | IOMMU DMA protection (Thunderclap; Markuze et al.) | What does page-granular IOMMU protection guarantee with shared mappings and deferred invalidation? | [DMA questions](research/security/application.md#questions-for-the-deep-angles) |
| R28 | Capsicum and capability interfaces (Fuchsia, WASI) | How do deployed capability interfaces handle delegation, attenuation and revocation, and what did adopting them cost? | [Capability questions](research/security/application.md#questions-for-the-deep-angles) |
| R29 | Trusted path and powerbox (EROS Trusted Window System, Qubes GUI) | How can user actions grant scoped authority over files, screen, input and clipboard without ambient permissions? | [User-intent questions](research/security/application.md#questions-for-the-deep-angles) |
| R30 | Information flow control (HiStar, Flume) | What does label-based flow control prevent that capabilities alone do not, and at what cost? | [Security scope](research/security/application.md#scope) |
| R31 | In-process sandboxing (RLBox, ERIM) | What isolation does a library sandbox give inside one address space, and what did deployment require? | [Security scope](research/security/application.md#scope) |
| R32 | Supply chain and boot integrity (TUF, xz backdoor) | Which update and build-chain attacks does signed metadata stop, and what remains? | [Threat-model question](research/security/application.md#should-the-threat-model-widen) |
| R33 | On-device model services (Apple, Windows, Android, Chrome) | What do shipped model services promise applications about interface, sharing, versioning, permissions and resource control, and what happened after shipping? | [Angle A questions](research/local-inference/application.md#angle-a-shipped-services-and-the-os-boundary) |
| R34 | GPU sharing for neural-network inference (REEF, PipeSwitch, Clockwork, Orion) | Which mechanisms let latency-critical work share a GPU with inference, at what preemption granularity, and which need control below the driver? | [Angle B questions](research/local-inference/application.md#angle-b-what-is-already-arbitrated) |
| R35 | Paged KV-cache management (vLLM, SGLang) | How do serving systems page, share, swap or recompute KV cache, and which mechanisms survive one user with hostile applications? | [Model memory questions](research/local-inference/application.md#model-memory-as-reclaimable-memory) |
| R36 | Learned OS policies (LinnOS) | When does a learned model inside an OS policy beat a heuristic after counting inference cost, misprediction and retraining? | [Local-inference scope](research/local-inference/application.md#scope) |
| R37 | LLM agents as the OS interface (AIOS) | What does an agent-facing OS interface need beyond existing APIs, and whose authority does the agent exercise? | [Local-inference scope](research/local-inference/application.md#scope); I06, I18 |
| R38 | Rust GPU kernels (Holk et al., Rust GPU, krnl) | What code can the CPU loop and GPU kernel share, and what must the build generate for each target? | [Rust kernel precedents](research/gpu/research.md#rust-kernels-and-automatic-device-selection) · I09 |
| R39 | SkePU 1 | When can an offline placement rule predict the faster backend, and how does keeping intermediate data on the GPU change the choice? | [SkePU findings](research/gpu/research.md#rust-kernels-and-automatic-device-selection) · I02 |

The *Seoul Report on Systems Research* summarizes the October 2025 SIGOPS workshop. It provides community perspectives on hardware specialization, AI and infrastructure. [SIGOPS report](https://www.sigops.org/2026/the-seoul-report-on-systems-research/)
[Seed §11](sources/OS-Research-Seed.md#11-suggested-reading-and-iteration-order)

## Project ideas

Each question below can be investigated independently. The seed gives the
original proposals for I01–I15. [Seed §7](sources/OS-Research-Seed.md#7-candidate-ideas-to-investigate-independently)

The [workstation performance proposals](research/workstation-performance/application.md)
cover read-only build inputs, short bursts of polling, CPU budgets that
follow requests, replacing obsolete work and sharing the L3 cache.

| ID | Idea | Question to test |
| --- | --- | --- |
| I01 | Application-defined abstractions | When do default policies, application hints, and direct control produce different outcomes under the same resource budget? [Cache policy comparison](research/exokernel/application.md#proposed-experiments) · [Read-only build inputs](research/workstation-performance/application.md#read-only-build-inputs) |
| I02 | Task-graph execution | How can a scheduler handle new dependencies, preemption, and deadlines across CPUs and accelerators? [CPU/GPU task model](research/gpu/application.md#a-cpugpu-task-model) and [placement experiment for slice calls and chains](research/gpu/application.md#first-experiment) · [Replacing obsolete work](research/workstation-performance/application.md#replacing-obsolete-work) |
| I03 | Asynchronous-first OS | What ordering, cancellation, and backpressure guarantees do shared command queues need? [Brief polling](research/workstation-performance/application.md#brief-polling-between-requests) · [Replacing obsolete work](research/workstation-performance/application.md#replacing-obsolete-work) |
| I04 | Zero-copy communication | When does transferring buffer ownership save enough copying to justify coordinating lifetimes and DMA? [Queue and buffer candidates](research/exokernel/application.md#candidates-for-modern-evaluation) |
| I05 | Persistent objects | How would references, permissions, and schemas survive a crash or an upgrade? [Read-only build inputs](research/workstation-performance/application.md#read-only-build-inputs) |
| I06 | Capability-based security | How can a client delegate limited authority, and how can the system revoke it? [Capability model](experiments/capability-model/README.md) and [property-test verdict](research/isolation/application.md#capability-layer-property-test-r06-i06-i15) · [Read-only build inputs](research/workstation-performance/application.md#read-only-build-inputs) · [CPU budget donation](research/workstation-performance/application.md#cpu-budgets-that-follow-requests) |
| I07 | Hot-swappable components | What must happen to live state and outstanding requests during replacement? |
| I08 | Transactional OS state | What can rollback promise once a device or a peer has observed an operation? |
| I09 | Hardware-aware compilation | Can hardware specialization preserve portability, reproducible builds, and safe upgrades? [Tagged Rust slice functions](research/gpu/application.md#tagged-rust-slice-functions) and [prior work on Rust kernels](research/gpu/research.md#rust-kernels-and-automatic-device-selection) |
| I10 | Intent-based allocation | How should the allocator arbitrate conflicting latency, throughput, or energy objectives? [CPU budget donation](research/workstation-performance/application.md#cpu-budgets-that-follow-requests) |
| I11 | Adaptive resource management | How do delayed or inaccurate measurements affect policy stability and overhead? |
| I12 | Compatibility as a library | Which semantics must be shared across clients to support existing software? [Library compatibility candidate](research/exokernel/application.md#candidates-for-modern-evaluation) |
| I13 | Application-declared reclaimability | Can advance declarations avoid a reclaim callback? Once eligibility is known, do regeneration-cost estimates reduce stalls? [Owner's original proposal](sources/OS-Research-Seed.md#8-expanded-original-idea-application-declared-reclaimable-memory-i13), [current candidate](research/exokernel/application.md#reclaimable-memory-and-regeneration-cost) and [revocation model](experiments/revocation/README.md) |
| I14 | AI-assisted specialization | How does assistance change the effort to implement, verify, and maintain a specialized policy? [Existing hypothesis](research/exokernel/application.md#levels-of-resource-control) |
| I15 | Driver portability and reuse | Which approaches to driver reuse cover the target PC's devices, and at what isolation and maintenance cost? [GeForce and Vulkan candidates](research/gpu/application.md#reusing-a-vulkan-implementation), [one Vulkan dispatch](experiments/vulkan-dispatch/README.md), [device recovery evidence](research/isolation/device-recovery.md), [native ownership against a driver VM](research/isolation/application.md#native-ownership-against-a-driver-vm) and [device rules under random sequences](research/isolation/application.md#capability-layer-property-test-r06-i06-i15) |
| I16 | Lifetime-aware SSD placement | Can an application's knowledge of which writes will expire together improve on placement inferred from update history? [Candidate and first experiment](research/ssd-storage/application.md#first-experiment) |
| I17 | Hints that cross budgets | Which application hints influence decisions across budgets, and can the system bound a lying client's harm to what flooding alone could cause? [Questions and proposed experiment](research/security/application.md#first-experiment-proposed) · [CPU budget donation](research/workstation-performance/application.md#cpu-budgets-that-follow-requests) |
| I18 | User intent as authority | Can trusted UI turn a user's action into a scoped, revocable grant that applications and agents receive? [User-intent questions](research/security/application.md#questions-for-the-deep-angles) |
| I19 | Isolating shared hardware under a latency target | Which side-channel mitigations can a workstation afford while it keeps foreground latency? [Shared-hardware questions](research/security/application.md#questions-for-the-deep-angles); required mitigations on Zen 3 in the [verdict](research/security/application.md#what-a-kernel-must-add-between-hostile-applications), costs unmeasured |
| I20 | Shared inference service | Is one shared model service worth more than per-application copies, and does it need OS mechanisms beyond file mapping, IPC and GPU scheduling? [Verdict conditions](research/local-inference/application.md#three-conclusions-to-reach) · [Replacing obsolete work](research/workstation-performance/application.md#replacing-obsolete-work) |
| I21 | Core use for selected desktop apps | Do reserved cores keep a selected app near its unloaded performance under a background build, or does the shared L3 and memory bandwidth of the Ryzen 7 5800X3D make cache control a precondition? [Core-use angle](research/core-use/application.md) · [Cache and bandwidth checks](research/workstation-performance/application.md#cache-and-bandwidth-controls) · [Brief polling](research/workstation-performance/application.md#brief-polling-between-requests) |

[architectures]: sources/OS-Research-Seed.md#3-research-map-alternative-os-architectures
[hardware]: sources/OS-Research-Seed.md#5-research-map-data-memory-and-hardware
[scheduling]: sources/OS-Research-Seed.md#6-research-map-scheduling-execution-and-io
