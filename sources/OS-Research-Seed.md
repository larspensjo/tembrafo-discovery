# My OS — Research seed and exploration backlog

> Status: initial exploration. This document is a starting point for iterative research, not a specification, architecture, or implementation plan.

> Historical seed. Current guidance, priorities and status live in [AGENTS.md](../AGENTS.md), the [backlog](../research-backlog.md) and the [handoff](../handoff.md).

## 1. Purpose and context

Explore how an efficient, flexible modern operating system could be designed from first principles. The eventual objective is to derive requirements, a high-level design, and an implementation roadmap from accumulated research and experiments. Implementation will likely take place in a separate repository.

The motivating interests are:

- Run on a regular modern PC, initially the machine available to the project owner. Investigate the hardware compatibility and driver problem rather than assuming a solution.
- Achieve excellent performance while allowing applications to use hardware and system resources in ways appropriate to their workloads.
- Use Rust for the core where practical, with particular attention to eliminating invalid states, limiting unsafe code, and expressing ownership and invariants in types.
- Reconsider conventional OS abstractions, boundaries, and policies rather than automatically reproducing Unix, Linux, or Windows.
- Reassess the development and maintenance cost of specialized functionality in an era of AI-assisted software engineering. Treat possible reductions in development effort as a hypothesis, not as evidence that runtime complexity, verification, or hardware support costs disappear.

These are project motivations and preferences, not a frozen requirements document. No specific kernel architecture, API, ABI, driver model, scheduler, memory model, or compatibility strategy has been accepted.

## 2. Instructions for future research agents

### Research method

Work bottom-up. Explore concepts independently on their own merits before attempting to integrate them. Do not assume a monolithic kernel, microkernel, exokernel, conventional process model, filesystem, POSIX API, or any other existing design is necessary.

For each research area:

1. Find the original paper or authoritative project documentation. Record its title, authors, venue, year, and stable URL when available.
2. Explain the fundamental idea and why it differs from traditional operating systems.
3. Identify the original problem, workload, hardware assumptions, and threat model.
4. Separate demonstrated results from claims or aspirations. Capture benchmark methodology, baselines, quantitative outcomes, and relevant limitations where available.
5. Identify architectural trade-offs, complexity, portability, failure modes, and potential security consequences.
6. Reevaluate the original trade-offs for modern PC hardware, Rust, contemporary compilers and programming techniques, and AI-assisted development.
7. Propose adaptations and original extensions without treating them as decisions. Consider counterexamples and simpler alternatives.
8. Identify relationships, synergies, and conflicts with other explored concepts. Link existing notes rather than duplicating them.
9. Record unresolved questions, falsifiable hypotheses, and possible small experiments. Prefer focused prototypes over building an entire OS to test one claim.
10. Update the research backlog and, when useful, the cross-topic synthesis. Do not silently promote a candidate to a requirement or accepted decision.

### Epistemic status

Use explicit labels where useful:

| Label | Meaning |
|---|---|
| Research finding | A result or architectural property supported by cited research; preserve its scope and assumptions. |
| Proposed adaptation | An existing research concept adapted to this project's possible environment. |
| Original hypothesis | A new idea or testable prediction from the project's discussions. |
| Experimentally validated | A result reproduced or measured in this project, with setup and limitations documented. |
| Accepted decision | A design choice explicitly agreed upon by the project owner. |

The project summaries below are preliminary research leads, not a systematic review or independently reproduced results. Candidate experiments and synthesis ideas are proposals. Do not invent benchmark values, claim experiments were performed, or infer user approval from inclusion in this document.

### Lightweight repository organization (suggestion, not mandatory)

Start with this single Markdown file. Split topics into separate notes only when they become large enough to benefit from it. A possible eventual organization:

```text
README.md                 # Purpose and research principles
research-seed.md          # This initial backlog and research map
research/                 # Detailed research notes, one concept or area per file
experiments/              # Reproducible experiments and results
synthesis.md              # Connections, conflicts, emerging principles
requirements.md           # Only once justified by research and agreed upon
architecture.md           # Only once synthesis is sufficiently mature
roadmap.md                # Only once meaningful implementation stages emerge
```

Use Git history to preserve the evolution of ideas. Avoid unnecessary administrative overhead, elaborate status systems, or duplicating information. New chat sessions can focus on a single research area; the relevant findings should be incorporated into the repository, not left solely in a chat transcript.

## 3. Research map: alternative OS architectures

### R01 — Exokernel: separation of protection and management

- **Original research:** Dawson R. Engler, M. Frans Kaashoek, James O'Toole Jr., *Exokernel: An Operating System Architecture for Application-Level Resource Management*, SOSP 1995. [Paper](https://doi.org/10.1145/224056.224076).
- **Core idea:** Securely expose low-level hardware resources to applications or library operating systems instead of imposing a single high-level abstraction. Separate resource protection from resource management. Different applications can implement different storage, networking, or memory policies.
- **Why explore it:** A game engine, database, and AI inference engine may know far more about their usage patterns than a generic kernel. They may benefit from different abstractions, not just different tuning knobs.
- **Questions:** How should resources be allocated, multiplexed, and revoked? What must remain centrally coordinated? How can ownership and revocation be expressed safely in Rust? Can shared reusable libraries prevent application developers from having to implement their own OS functionality? Does AI assistance make customized policies substantially cheaper to develop and verify?
- **Experiment candidate:** Compare a generic memory or I/O policy with an application-specific policy under competing workloads, measuring both performance and implementation complexity.
- **Connections:** Arrakis, Demikernel, unikernels, capability security, application-declared reclaimability (I13).

### R02 — Arrakis: the operating system as control plane

- **Original research:** *Arrakis: The Operating System is the Control Plane*, OSDI 2014. [Project](https://arrakis.cs.washington.edu/) · [Paper](https://www.usenix.org/conference/osdi14/technical-sessions/presentation/peter).
- **Core idea:** The OS sets up resource allocation, isolation, and permissions, while applications access suitable hardware I/O queues directly on the data path. The kernel need not mediate each operation.
- **Why explore it:** Modern NVMe, NIC queues, DMA, IOMMUs, interrupt steering, and device virtualization may allow control/data plane separation on some hardware.
- **Questions:** Which commodity devices expose appropriate isolation? What fallback is needed for shared consumer devices? How are fairness, revocation, queue exhaustion, and device resets handled?
- **Experiment candidate:** Compare mediated and directly accessible I/O queues in a controlled prototype; measure throughput, tail latency, and isolation under contention.
- **Connections:** Exokernel, Demikernel, asynchronous queues, user-mode drivers.

### R03 — Barrelfish: the multikernel

- **Original research:** *The Multikernel: A New OS Architecture for Scalable Multicore Systems*, SOSP 2009. [Paper](https://www.microsoft.com/en-us/research/publication/the-multikernel-a-new-os-architecture-for-scalable-multicore-systems/) · [Project](https://barrelfish.org/).
- **Core idea:** Treat a multicore machine as a distributed system. Use explicit message passing between independently executing kernel instances and avoid assuming all kernel state must be shared coherently.
- **Why explore it:** Chiplets, heterogeneous cores, NUMA, GPUs, NPUs, and multiple memory domains make locality and communication costs increasingly relevant.
- **Questions:** Where is shared memory still cheaper? What state must be replicated or synchronized? What does consistency mean for resource allocation? Can the topology be discovered and used dynamically?
- **Experiment candidate:** Compare shared-lock, per-core ownership, and message-passing resource allocators under different contention and topology conditions.
- **Connections:** Caladan, LegoOS, task graphs, topology-aware scheduling.

### R04 — MirageOS: unikernels and library operating systems

- **Original research:** *Unikernels: Library Operating Systems for the Cloud*, ASPLOS 2013. [Paper](https://doi.org/10.1145/2451116.2451167) · [Project](https://mirage.io/).
- **Core idea:** Link an application with only the OS functionality it needs into a specialized image, commonly running as a virtual machine. No universal process or system call interface is necessarily required inside that image.
- **Why explore it:** Compile-time composition can eliminate unused code, specialize interfaces, and potentially shrink the trusted or exposed surface. Similar techniques might work for components within a general-purpose system.
- **Questions:** What should be linked into an application versus shared as a service? How do updates, debugging, interoperability, resource contention, and code duplication work?
- **Experiment candidate:** Build a minimal Rust service from reusable components and compare its footprint and call path to a conventional service and a shared-service alternative.
- **Connections:** Exokernel, Junction, Flux, compatibility libraries, specialization.

## 4. Research map: safety, isolation, and evolvability

### R05 — Singularity: software-isolated processes

- **Original research:** Microsoft Research, *Singularity: Rethinking the Software Stack*, 2007. [Project](https://www.microsoft.com/en-us/research/project/singularity/overview/).
- **Core idea:** Use a type-safe language, verification, and restricted communication interfaces to isolate components, rather than requiring a hardware address-space boundary for every interaction.
- **Questions:** Which guarantees require more than memory safety? What about unsafe code, FFI, DMA, denial of service, side channels, and malicious binaries? Can Rust enforce relevant ownership and communication contracts?
- **Experiment candidate:** Compare typed in-address-space component calls, shared-memory IPC, and hardware-isolated IPC for equivalent service contracts.
- **Connections:** RedLeaf, Theseus, Asterinas, seL4.

### R06 — seL4: verified capability microkernel

- **Original research:** *seL4: Formal Verification of an OS Kernel*, SOSP 2009. [Project and verification documentation](https://sel4.systems/) · [Paper](https://doi.org/10.1145/1629575.1629596).
- **Core idea:** Minimize the privileged kernel and use explicit capabilities to control access to objects. Formally verify important kernel properties for specified configurations and assumptions.
- **Questions:** Which invariants could Rust enforce statically? Which require formal proof? What is the cost of capability derivation, delegation, revocation, and IPC? What is outside the verified boundary?
- **Experiment candidate:** Model a small capability allocator and prove or property-test that unauthorized access and invalid ownership transitions cannot occur.
- **Connections:** Exokernel, CHERI, Rust ownership, control/data plane separation.

### R07 — Theseus: intrinsic language safety and state management

- **Original research:** *Theseus: an Experiment in Operating System Structure and State Management*, OSDI 2020. [Paper](https://www.usenix.org/conference/osdi20/presentation/boos).
- **Core idea:** Use Rust's language mechanisms to express OS structure, ownership, and invariants; reduce hidden dependencies between components and make live evolution possible.
- **Why explore it:** Memory safety alone does not eliminate architecture-level coupling. Explicit ownership and state dependencies could improve recovery, replacement, and long-term maintenance.
- **Questions:** How can components be quiesced or replaced while references exist? How can state be migrated across versions? What happens during partial failure or interrupted updates? Which invariants cannot be encoded in safe Rust?
- **Experiment candidate:** Build two replaceable services with explicit state ownership and test replacement while clients are active, including rollback and outstanding requests.
- **Connections:** RedLeaf, transactional state, hot swapping, Asterinas.

### R08 — RedLeaf: language-based isolation and recoverable drivers

- **Original research:** *RedLeaf: Isolation and Communication in a Safe Operating System*, OSDI 2020. [Paper](https://www.usenix.org/conference/osdi20/presentation/narayanan-vikram).
- **Core idea:** Use Rust-based software isolation domains, controlled cross-domain references and ownership transfer, and mechanisms for recovering failed components such as drivers.
- **Why explore it:** Conventional isolated user-mode services can incur switching and copying overhead. Language-level isolation may reduce those costs under a suitable trust model.
- **Questions:** How does recovery handle in-flight operations and external device state? Can memory be reclaimed after a failure? Can untrusted third-party code run safely in the same address space? Which hardware protections remain necessary?
- **Experiment candidate:** Fault-inject a Rust driver-like service and measure resource reclamation, service restart, and the handling of outstanding requests.
- **Connections:** Theseus, Singularity, capabilities, driver isolation and ownership transfer.

### R09 — CHERI: fine-grained hardware capabilities

- **Original research:** Cambridge/SRI, Capability Hardware Enhanced RISC Instructions. [Project](https://www.cl.cam.ac.uk/research/security/ctsrd/cheri/).
- **Core idea:** Extend the hardware instruction set and pointer representation with bounds and permissions to enforce fine-grained memory authority.
- **Questions:** How can a Rust OS exploit hardware capabilities, and what properties are portable to conventional x86-64? How are capability revocation, temporal safety, and interoperability handled? Distinguish CHERI hardware capabilities from seL4-style kernel object capabilities.
- **Experiment candidate:** Study a CHERI emulator or supported target and compare a capability-oriented interface with software-enforced alternatives.
- **Constraint:** CHERI must not be assumed available on the project's regular PC.

### R10 — Asterinas: the Rust framekernel

- **Original research:** Asterinas project; framekernel architecture, public research descriptions from 2025 onward. [USENIX article](https://www.usenix.org/publications/loginonline/asterinas-rust-based-framekernel-reimagine-linux-2020s) · [Project](https://asterinas.github.io/).
- **Core idea:** Confine unsafe foundational operations in a framework with safe interfaces; implement higher-level kernel services in safe Rust while retaining a shared-address-space architecture and pursuing Linux compatibility.
- **Questions:** How small and auditable can the unsafe boundary become? How can safe wrappers express hardware invariants? What classes of logic bugs remain? Where does Linux compatibility influence design?
- **Experiment candidate:** Prototype an unsafe hardware/resource boundary exposed through a narrow Rust interface and attempt misuse via safe callers; inspect soundness assumptions.
- **Connections:** Theseus, RedLeaf, seL4, compatibility layers.

## 5. Research map: data, memory, and hardware

### R11 — Twizzler: data-centric operating systems

- **Original research:** *Twizzler: a Data-Centric OS for Non-Volatile Memory*, USENIX ATC 2020. [Paper](https://www.usenix.org/conference/atc20/presentation/bittman) · [Project](https://twizzler.io/).
- **Core idea:** Make shareable, persistent memory objects central to the programming model. Applications can reference data across objects and address spaces, reducing the need to serialize data through a traditional file interface.
- **Why explore it:** Persistent object identities, direct sharing, and stable references could simplify communication and application restart even if the project does not adopt byte-addressable nonvolatile memory.
- **Questions:** How should object references, schemas, permissions, consistency, durability, and versioning work? Which advantages depend on nonvolatile memory hardware? What is the cost of emulating persistence with ordinary RAM and NVMe? How should Rust model persistent lifetimes and ownership?
- **Experiment candidate:** Compare a persistent object store with serialized file-based state for restart time, update latency, memory consumption, and crash consistency.
- **Connections:** Transactional state, capability security, zero-copy communication, reconstructible memory.

### R12 — LegoOS: hardware disaggregation

- **Original research:** *LegoOS: A Disseminated, Distributed OS for Hardware Resource Disaggregation*, OSDI 2018. [Paper](https://www.usenix.org/conference/osdi18/presentation/shan).
- **Core idea:** Independently manage disaggregated processor, memory, and storage resources, presenting a logical system assembled from resource pools over a fast interconnect.
- **Why explore it:** Even a single modern PC increasingly contains heterogeneous compute and memory resources. Local topology, device memory, and interconnect bandwidth might benefit from explicit resource models. Extending the idea to GPU pools is a proposed adaptation, not a claim about the original prototype.
- **Questions:** When does remote access latency overwhelm pooling benefits? How should locality and failures be represented? Which principles are valuable on one physical machine? What future role could CXL or network-attached resources play?
- **Experiment candidate:** Simulate resource placement across unequal memory tiers and compare locality-aware versus uniform-resource scheduling.
- **Connections:** Barrelfish, task graphs, hardware-aware resource allocation, intent-based allocation.

## 6. Research map: scheduling, execution, and I/O

### R13 — Shenango: fine-grained core allocation

- **Original research:** *Shenango: Achieving High CPU Efficiency for Latency-sensitive Datacenter Workloads*, NSDI 2019. [Paper](https://www.usenix.org/conference/nsdi19/presentation/ousterhout).
- **Core idea:** Reallocate CPU cores among competing applications at microsecond timescales, using workload-aware scheduling to improve utilization while preserving low latency.
- **Questions:** How well does the approach generalize beyond datacenter servers? What is the cost of migration, cache disruption, monitoring, and waking parked cores? Can it handle a mixture of desktop applications, games, and background workloads?
- **Experiment candidate:** Run bursty latency-sensitive tasks and throughput-oriented tasks concurrently; compare static assignment against dynamic core allocation.
- **Connections:** Caladan, ghOSt, intent-based scheduling, task graphs.

### R14 — Caladan: contention-aware scheduling

- **Original research:** *Caladan: Mitigating Interference at Microsecond Timescales*, OSDI 2020. [Paper](https://www.usenix.org/conference/osdi20/presentation/fried).
- **Core idea:** Detect and mitigate interference between workloads from shared hardware resources, not merely contention for CPU time. React rapidly to execution resource and memory hierarchy interference.
- **Questions:** Which hardware counters are available and reliable? How should the system distinguish resource interference from workload changes? How do heterogeneous cores, GPUs, cache domains, and memory bandwidth affect the policy?
- **Experiment candidate:** Measure latency-sensitive workloads under controlled cache and memory-bandwidth interference; compare a conventional scheduler with a contention-aware one.
- **Connections:** Barrelfish, Shenango, adaptive resource management.

### R15 — ghOSt: userspace scheduling policy

- **Original research:** *ghOSt: Fast & Flexible User-Space Delegation of Linux Scheduling*, SOSP 2021. [Paper](https://research.google/pubs/ghost-fast-and-flexible-user-space-delegation-of-linux-scheduling/).
- **Core idea:** Delegate scheduling policy to userspace while retaining necessary enforcement mechanisms in the kernel. Scheduling becomes more independently programmable and replaceable.
- **Questions:** How should policy modules be authorized and bounded? What happens if a policy service crashes or stalls? Can different applications select or compose policies without undermining global fairness?
- **Experiment candidate:** Implement two competing scheduling policies behind one mechanism and evaluate policy replacement, overhead, and failure recovery.
- **Connections:** Exokernel, sched_ext, Shenango, intent-based scheduling.

### R16 — Demikernel: portable kernel-bypass I/O

- **Original research:** *I'm not dead yet! The role of the operating system in a kernel-bypass era*, HotOS 2021. [Paper](https://www.microsoft.com/en-us/research/publication/im-not-dead-yet-the-role-of-the-operating-system-in-a-kernel-bypass-era/) · [Project](https://github.com/demikernel/demikernel).
- **Core idea:** Provide a common, low-overhead I/O interface across kernel-bypass and other I/O backends, without requiring applications to implement every hardware-specific detail.
- **Questions:** What abstraction preserves both portability and performance? How can buffers and completions be owned safely across asynchronous operations? How should cancellation, backpressure, and device failures work?
- **Experiment candidate:** Design one typed asynchronous I/O interface with two backends and compare overhead, ergonomics, and cancellation semantics.
- **Connections:** Arrakis, zero-copy communication, asynchronous-first OS, compatibility libraries.

### R17 — Junction: userspace OS with Linux compatibility

- **Original research:** Junction OS, research project reported in 2024. [Project and source](https://github.com/JunctionOS/junction).
- **Core idea:** Move substantial OS functionality into userspace while running existing Linux applications. Investigate efficient system call paths, scheduling, and application execution under an alternative runtime architecture.
- **Questions:** What subset of Linux behavior is supported? Which compatibility features incur the greatest costs or complexity? Can compatibility be isolated from the native architecture rather than dictate it?
- **Experiment candidate:** Explore a minimal userspace ABI translation layer and run a small existing program without adding its abstractions to the underlying core.
- **Connections:** Unikernels, Flux, compatibility as a library, Exokernel.

### R18 — Linux sched_ext: extensible scheduling with eBPF

- **Original research / implementation:** Linux sched_ext, introduced in Linux 6.12 (2024). [Kernel documentation](https://docs.kernel.org/scheduler/sched-ext.html).
- **Core idea:** Implement scheduling policies through BPF programs with kernel-provided safety and fallback mechanisms, allowing new policies without maintaining a custom kernel scheduler.
- **Questions:** What is the expressiveness versus verification and runtime cost trade-off? What useful constraints prevent a faulty scheduler from breaking the whole system? Could equivalent safeguards be expressed in Rust or a constrained policy language?
- **Experiment candidate:** Test policies on a Linux reference system before designing a custom OS scheduler; measure utilization, fairness, responsiveness, and overhead.
- **Connections:** ghOSt, Exokernel, adaptive resource allocation.

### R19 — Flux: Linux as a high-performance library OS (provisional lead)

- **Reference from initial discussion:** [DOI 10.1145/3830418.3843881](https://doi.org/10.1145/3830418.3843881), reported as 2026.
- **Reported idea:** Reuse Linux as a library OS while reconsidering system call paths, scheduling, and interrupt delivery.
- **Verification required:** Confirm the exact paper title, DOI, authors, publication date, architecture, and demonstrated results before treating this description as a research finding. This entry preserves a lead rather than asserting that the reference has been verified.
- **Questions:** Could an existing kernel serve as a compatibility implementation rather than define the architecture of a new OS? What isolation, maintenance, and resource-coordination costs would follow?
- **Connections:** Junction, MirageOS, compatibility libraries, kernel bypass.

## 7. Candidate ideas to investigate independently

These are proposed directions from the initial discussion. Some overlap established research; their novelty and viability are not yet determined. Treat each as independently adoptable, rejectable, or modifiable.

| ID | Candidate idea | Concept and key question |
|---|---|---|
| I01 | Application-defined abstractions | Let applications choose their own scheduling, caching, networking, and storage strategies through reusable components. What mechanisms should remain globally enforced? |
| I02 | Task-graph execution | Submit work and dependency graphs instead of manually managing threads; explore scheduling across CPUs, GPUs, and accelerators. How can dynamic work, deadlines, and preemption be expressed? |
| I03 | Asynchronous-first OS | Use shared command and completion queues in place of many synchronous system calls. What are the cancellation, ordering, wakeup, and backpressure semantics? |
| I04 | Zero-copy architecture | Transfer or share memory ownership rather than copy buffers between subsystems. Where is copying cheaper, safer, or unavoidable? How do DMA, lifetime and access rights interact? |
| I05 | Persistent object model | Replace some file-based serialization with persistent object graphs. How are crash consistency, references, access rights, and data schema evolution handled? |
| I06 | Capability-based security | Associate resource access with explicit capabilities instead of primarily deriving rights from user identity. How should authority be transferred, delegated, attenuated, and revoked? |
| I07 | Hot-swappable components | Replace, upgrade, or restart services while the rest of the system continues operating. How can state and in-flight operations survive component replacement? |
| I08 | Transactional OS state | Explore snapshots, rollback, and recovery of selected system and application state. What constitutes a transaction when external hardware or networks have irreversible effects? |
| I09 | Hardware-aware compilation | Specialize OS components for actual hardware and workloads. How can portability, reproducible builds, validation, and upgrade safety be preserved? |
| I10 | Intent-based allocation | Let applications specify latency, throughput, deadlines, bandwidth, or energy objectives instead of just priorities or core assignments. How should the system arbitrate conflicting and infeasible requests? |
| I11 | Adaptive resource management | Optimize scheduling, memory placement, and energy use from runtime measurements. How do feedback delays, instability, overhead, and incorrect predictions affect results? |
| I12 | Compatibility as a library | Provide POSIX/Linux or Windows compatibility as optional environments, not necessarily as native kernel APIs. What minimum semantics are needed to support useful existing software? |
| I13 | Application-declared reclaimability | Let applications declare in advance which memory can be discarded, how costly it is to reconstruct, and how it can be regenerated. Can the OS reclaim memory without synchronously invoking application callbacks? See section 8. |
| I14 | AI-assisted specialization and maintenance | Reevaluate the cost of implementing and maintaining application-specific policies, drivers, and specialized libraries with AI tools. How can generated code, especially unsafe and concurrent code, be validated? |
| I15 | Driver portability and reuse | Investigate reusable driver frameworks, existing driver reuse, hardware virtualization, standardized device protocols, and fault isolation as ways to reduce the commodity-PC hardware support burden. Avoid selecting a driver model before comparing alternatives. |

## 8. Expanded original idea: application-declared reclaimable memory (I13)

### Motivation

Traditional systems often infer the value of data from recency or frequency of access and may page out data to storage. Applications can sometimes provide much stronger semantic information: caches, intermediate results, derived assets, decoded textures, and other state may be reconstructible and need not be written to swap.

The project owner's idea is to let applications **declare reclaimability in advance**, including how expensive data is to regenerate. The OS could use this information when deciding what to discard. Prefer investigating mechanisms that avoid asking an application to run a callback at the moment of reclaim: callback completion time is not inherently bounded or predictable.

### Proposed exploration (not an accepted design)

- Explore memory objects that can transition between resident, reclaimed, and regenerating states. Determine whether handles, explicit access APIs, page faults, or typed leases should trigger or coordinate reconstruction.
- Consider a cost model including memory bytes freed, reconstruction CPU/GPU time, I/O and energy cost, expected probability of reuse, latency criticality, and dependencies. A simple initial hypothesis is to favor low expected reconstruction cost per byte freed, subject to fairness and deadlines.
- Separate the act of revoking access and reclaiming physical pages from the potentially expensive act of rebuilding content. A reclaim operation may still need synchronization, unmapping, TLB invalidation, or DMA quiescence; it is not automatically constant-time or deterministic.
- Investigate Rust types and ownership constraints that prevent access to discarded data and prevent concurrent reconstruction races. Reclaim must not invalidate ordinary Rust references that remain legally usable.
- Explore both kernel-level primitives and library-level implementations before choosing the boundary. Compare with existing discardable/purgeable memory, `madvise`, application caches, and related research rather than assuming novelty.

### Unresolved questions

- Can the OS trust cost declarations from applications? What happens if costs become stale or are deliberately exaggerated?
- Is the unit of reclaim a page, an object, an allocation group, or a graph of dependent objects?
- How should pinning, active access, dirty state, device memory, and DMA be handled safely?
- Can applications tolerate unexpected reconstruction latency? Can the system prefetch or regenerate proactively?
- How should memory pressure interact with swap, compression, conventional eviction, and background processes?
- Can resource arbitration account for the CPU or GPU work caused by reclaim itself?

### Candidate experiment

Build a userspace simulation or Rust prototype managing reconstructible objects with variable size, rebuild cost, and access patterns. Compare LRU, random eviction, size-aware eviction, and expected-cost-aware eviction under identical memory budgets. Measure peak memory, total rebuild work, throughput, access tail latency, and fairness. Then investigate concurrency and safe revocation with active leases. No kernel implementation is needed to begin testing the policy hypothesis.

## 9. Cross-topic synthesis: relationships worth investigating

This is a preliminary research map, not an architecture. Different concepts may apply to different workloads or subsystems.

| Relationship | Potential synergy | Potential conflict or question |
|---|---|---|
| Exokernel + Arrakis + Demikernel | Separate protection/control from policy and high-performance data paths. | Hardware queues and isolation are not universally available; resource contention remains global. |
| Exokernel + unikernels + Junction | Specialized library OSs and optional compatibility environments. | Code duplication, fragmented policies, application isolation, and maintenance. |
| Singularity + Theseus + RedLeaf + Asterinas | Use Rust and typed interfaces for isolation, explicit ownership, and component recovery. | Memory safety is not a complete security boundary; unsafe code, hostile binaries, side channels, and DMA remain. |
| seL4 + CHERI + Exokernel | Explicit authority for resources and small enforcement mechanisms. | Capability systems at different abstraction levels are not interchangeable; revocation and hardware portability. |
| Barrelfish + LegoOS + task graphs | Model topology and heterogeneous resources explicitly. | Distributed coordination may be more expensive than shared-state techniques on some PC workloads. |
| Shenango + Caladan + ghOSt + sched_ext | Flexible, responsive scheduling aware of interference and workload objectives. | Monitoring and migration costs, policy instability, starvation, and isolation. |
| Twizzler + zero-copy + transactional state | Directly share data, persist object identities, and support recovery. | Mutable sharing complicates consistency, versioning, authorization, and fault isolation. |
| Theseus + RedLeaf + transactional state | Recover or replace independently owned components. | External device and network operations may be irreversible; persistent references can hinder replacement. |
| Reclaimability + intent-based allocation | Use application semantics and regeneration cost in global memory policy. | Reclamation can increase compute demand and latency; safe revocation and truthful hints are challenging. |
| AI assistance + application specialization | Reduce the human cost of bespoke policies and components. | Generated code still requires correctness evidence; specialization can increase the testing and maintenance surface. |

### Potential common principles (hypotheses)

- Separate mechanism from policy where doing so delivers measurable value.
- Separate protection and resource arbitration from workload-specific abstractions.
- Avoid unnecessary work on common execution paths; minimize data copies and costly transitions where appropriate.
- Use language-level invariants to prevent invalid states rather than relying solely on runtime checks.
- Model physical resources and topology explicitly where they affect performance.
- Make optionality and replaceability first-class where the benefit exceeds complexity.
- Let applications supply semantic information that cannot reliably be inferred from generic OS observations.

These principles may conflict. For example, distributed policy decisions can be flexible but globally inefficient, and zero-copy sharing can undermine isolation or independent recovery. The purpose of research is to identify where each principle works, not to maximize all of them simultaneously.

### Hypothetical architectural combination from the initial discussion

One possible combination of Exokernel, Theseus, Barrelfish, and RedLeaf ideas was sketched as follows:

```text
Game engine        AI engine          Database
    |                  |                  |
Specialized OS     Specialized OS     Specialized OS
library            library            library
    +------------------+------------------+
    | Optional memory-safe, replaceable services     |
    | Networking, storage, drivers, object management |
    +------------------------------------------------+
    | Programmable resource coordination             |
    | Tasks, deadlines, locality, energy             |
    +------------------------------------------------+
    | Minimal capability-based protection mechanism  |
    +------------------------------------------------+
    | CPU | GPU | NPU | RAM | NVMe | Other hardware   |
    +------------------------------------------------+
```

This is merely a candidate thought experiment from the first discussion, not a preferred design, an architectural commitment, or the target for subsequent research. Whether services should be shared, whether a single privileged kernel is appropriate, and how resources are represented all remain open.

## 10. Evaluation framework for experiments

Experiments should compare alternatives rather than just demonstrate that a chosen implementation works. Start with isolated mechanisms and extend complexity only when needed.

| Dimension | Examples of measurements |
|---|---|
| Performance | Throughput, median and tail latency, CPU cycles, copies, context switches, memory bandwidth, cache misses, migration overhead. |
| Resource efficiency | Peak/resident memory, bytes of reclaimable memory, utilization, energy per operation, interference between workloads. |
| Flexibility | Ability to add, replace, compose, or specialize policies and components without modifying unrelated code. |
| Safety and security | Soundness of unsafe boundaries, authorization, isolation, fault injection, resource cleanup, denial-of-service resilience. |
| Robustness | Backpressure, cancellation, failure recovery, concurrent access, invalid input, interrupted updates, crash consistency. |
| Engineering cost | API complexity, amount and concentration of unsafe code, testing burden, maintenance effort, dependency surface, portability. |
| Compatibility | Hardware requirements, fallback behavior, existing software support, constraints imposed by legacy APIs. |

Candidate initial workloads include bursty interactive work, frame-deadline-sensitive game-like work, compute-bound or memory-bandwidth-bound processing, streaming I/O, reconstructible caches, and multiple competing applications. Where possible use ordinary PC hardware and Linux/Windows userspace prototypes, simulators, or QEMU before writing a full OS. A benchmark should document the hardware, software versions, baseline, workload, warmup, repetitions, and limitations. No benchmarks have yet been carried out or reproduced for this project.

## 11. Suggested reading and iteration order

The following is a suggested starting order inherited from the initial discussion, not a priority decision. Research topics can be pursued independently or in parallel.

1. R01 — Exokernel: question the fundamental responsibility of the OS.
2. R03 — Barrelfish: question the single shared-machine model.
3. R07 — Theseus: explore state ownership and evolvability through Rust.
4. R08 — RedLeaf: explore language isolation, ownership transfer, and recovery.
5. R11 — Twizzler: question the application/data/storage abstraction boundary.
6. I13 — Application-declared memory reclaimability: examine a concrete original hypothesis alongside prior art.
7. Explore other topics from the research map according to the questions that arise.

Additional broad research lead: [The Seoul Report on Systems Research (reported 2026)](https://www.sigops.org/2026/the-seoul-report-on-systems-research/). Verify publication details and contents before using as evidence; this link was suggested in the initial discussion as a potential overview of future systems research.

## 12. Starting state and handoff checklist

- **Accepted architecture decisions:** none.
- **Accepted implementation roadmap:** none.
- **Experimentally validated findings in this project:** none yet.
- **Current phase:** exploration and collection of ideas, followed by investigation of relationships and possible combinations.
- **Research backlog:** R01–R19 and I01–I15 above. All are open; Exokernel has been discussed preliminarily but still requires a dedicated research note with primary-source evidence and analysis.
- **Reference status:** links and descriptions are carried forward from the initial discussion, with some canonical paper references added. This seed is not an independently verified literature review. In particular, confirm the provisional Flux and Seoul Report leads before citing them as established research.

### Suggested prompt for the next research agent

> Read this research seed document as context. Pick the research topic I specify and investigate it bottom-up using the original research papers and authoritative sources. Explain the core mechanism, the problem it was designed to solve, demonstrated results, assumptions, limitations, and relevance to modern commodity PC hardware. Evaluate how Rust and AI-assisted development could change its trade-offs. Explore possible adaptations and original ideas, identify connections and conflicts with the other topics in the research map, and propose focused experiments. Update the repository's research notes and link related topics. Clearly separate established evidence, hypotheses, proposed adaptations, experimentally validated findings, and explicitly accepted decisions. Do not commit to an OS architecture or turn proposals into requirements without my approval. Keep the documentation concise and easy to evolve.
