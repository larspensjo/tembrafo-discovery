# Staged isolation research review, 2026-12-04

The first three findings affect the next revocation experiment. File locations refer to the staged snapshot against `7516269`.

### P1 · Match each completion to one outstanding command

`research/isolation/application.md:257–260` and `handoff.md:70–75`. The existing model permits two outstanding requests to the same region. Both have the same region index and generation. A duplicate completion for the first can therefore retire the second if the runtime checks only for a matching region. Looking up the current generation after reusing a device command ID can likewise give an old completion the new generation. Have the trusted runtime consume exactly one submission identified by the device-reported key, bind that submission to its region generation, and specify when the key can safely be reused. Exercise duplicate, out-of-order and post-reset completions in the proposed model. [Existing model](../experiments/revocation/model.rs) · [NVMe Base Specification, completion entry fields](https://nvmexpress.org/wp-content/uploads/NVM-Express-Base-Specification-Revision-2.3-2025.08.01-Ratified.pdf#page=165)

### P1 · Distinguish allocating from untyped memory from resetting it

`research/isolation/sel4.md:140–144` and `research/isolation/application.md:233–236`. In seL4 17.0.0, a second `Untyped_Retype` may succeed while the first object is live. The kernel allocates past the current watermark if space remains. Removing all children lets it reset the watermark and reuse previously allocated bytes. The blanket `seL4_RevokeFirst` rule would make the planned property test reject legal allocations. Correct the research note and use whole-region reclamation as the analogy for Tembrafo's discard check. [seL4 17.0.0 allocation logic](https://github.com/seL4/seL4/blob/17.0.0/src/object/untyped.c#L155-L194)

### P2 · Give each device a defensible DMA recovery criterion

`handoff.md:77–82` and `research/isolation/application.md:97–99`. A command completion covers that command. Invalidating an I/O mapping protects the old physical range once the required drains finish, but a device with queued work can issue DMA again if the same I/O address is remapped. The three listed specifications also leave the I225-V and RTX queue-completion semantics unspecified. Ask separately when the old frame can be released and when a queue or I/O address can be reused. Require device-specific evidence for the latter, and allow an unresolved verdict for a device whose reset or completion contract is unavailable. [AMD IOMMU specification, invalidation and domain teardown](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/specifications/48882_IOMMU.pdf#page=128) · [Workstation device inventory](../environment.md)

### P2 · Reconcile the accepted application policy before it enters the log

`decision-log.md:115–123` assigns selection of wall-less apps to the owner, while `research/isolation/application.md:351–358` explicitly defers who selects them. The application note also opens by calling every proposal a candidate, including the two decisions accepted later in the same file. A subsequent session could implement an unapproved admission policy or reopen an approved boundary. Record the hardware-first path and shared interface as settled, align the selector wording with the owner's actual approval, and identify the remaining decisions in the topic note. [Option D and the recorded approval](../research/isolation/application.md#option-d-two-application-paths) · [Decision-log rules](../decision-log.md#how-to-use)

### P2 · Scope seL4's proofs to the configuration and code they cover

`research/isolation/research.md:17` says functional correctness holds everywhere. The SMP and MCS examples in the staged notes already fall outside that claim. The 2009 study also assumed the correctness of its assembly, although `research/isolation/sel4.md:18–24` counts those 600 lines as covered. Qualify the overview by verified configuration, distinguish the C proof from the size of the kernel it describes, and add the separate AArch32 hypervisor configuration to the table at line 97. That configuration has a C refinement proof with fastpath and a different set of security theorems from the ordinary AArch32 build. [Verified configurations](https://docs.sel4.systems/projects/sel4/verified-configurations.html) · [Klein et al., SOSP 2009](https://www.sigops.org/s/conferences/sosp/2009/papers/klein-sosp09.pdf)

### P2 · Limit the Intel-only IOMMU conclusion to x86

`research/isolation/research.md:20` and `synthesis.md:190–193` describe all seL4 device translation as Intel-only. seL4 also provides an Arm SMMUv2 interface, and the 17.0.0 release records fixes to Arm I/O page tables. Keep the lack of AMD IOMMU support as the workstation finding. Distinguish the architectures with implemented device translation from the configurations covered by verification. [seL4 hardware I/O manual](https://github.com/seL4/seL4/blob/17.0.0/manual/parts/io.tex) · [17.0.0 release notes](https://docs.sel4.systems/releases/sel4/17.0.0)

### P2 · Apply the one-mapping limit to the frame capability

`research/isolation/sel4.md:175–178`. The wording rules out a physical buffer being mapped to both a CPU and a device. seL4 tracks one mapping per frame capability. Separate copies can refer to the same physical frame and track separate CPU and I/O mappings. Clarify the unit of the restriction so the driver comparison accounts for every mapping that can keep a shared DMA buffer accessible. [seL4 mapping tutorial](https://docs.sel4.systems/Tutorials/mapping.html) · [seL4 mapping APIs](https://docs.sel4.systems/projects/sel4/api-doc.html)

### P2 · Identify what must be trusted for CHERI isolation with DMA

`research/isolation/cheri.md:71–79`. The trusted-base table puts DMA devices outside the TCB because CHERI does not mediate their accesses. An unconstrained DMA master can overwrite protected data even when its writes clear capability tags. Process integrity then depends on the device and the software programming it. State the two cases explicitly. Unconfined DMA requires trust in those components. A configured IOMMU can narrow that trust, with the IOMMU and its owner enforcing the boundary. [CHERI DMA paper, §§6.2 and 7.1](https://www.cl.cam.ac.uk/~atm26/pubs/2020cheri-dma.pdf)

### P2 · Correct the Singularity IPC baseline

`research/isolation/singularity.md:131–145`. The 2,580-cycle one-byte round trip is HIP-R3, where the communicating processes share a ring-3 protection domain. HIP-R3-S puts each process in a separate domain and incurs the cross-domain copy. Relabel the table row. In the application note, identify the paging-disabled baseline for the quoted WebFiles penalties of 33.0% and 37.7%. Against the paged SIP baseline the paper reports 25.1% and 29.6%. This distinction matters for the planned PCID and address-space-switch comparison. [Aiken et al., §§4.1–4.3 and Table 1](https://research.cs.wisc.edu/areas/os/Seminar/schedules/papers/Deconstructing_Process_Isolation_final.pdf#page=8)

### P2 · Distinguish the distribution format, source language and compiler trust

`research/isolation/application.md:55–59, 295–300` treats local compilation as necessary for language isolation and says a checked format would exclude C and C++. These claims narrow the candidate set before a format has been chosen. Emscripten already compiles C and C++ to WebAssembly. Verve independently checked compiler output, so its safety argument depended on the checker regardless of where compilation ran. Attribute Singularity's porting constraints to its verifiable MSIL, keep local compilation as the owner's candidate, and evaluate source compatibility and the verifier's guarantees per format. [Emscripten toolchain](https://emscripten.org/docs/introducing_emscripten/about_emscripten.html) · [Verve, §1.1](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/pldi117-yang.pdf)

### P2 · Scope the same-address-space confidentiality claim to the evidence

`research/isolation/research.md:476–480` and `research/isolation/application.md:340–345`. The notes extend a result from V8 to every candidate checker, runtime and target CPU. Later work on Swivel evaluates compiler defenses under an explicit Spectre model. Attribute the 2019 conclusion to its authors, treat shared-address-space confidentiality as unestablished for Tembrafo, and carry the specific runtime, hardware assumptions and cost into R25. [V8 authors' findings](https://arxiv.org/abs/1902.05178) · [Swivel, USENIX Security 2021](https://www.usenix.org/conference/usenixsecurity21/presentation/narayan)

### P3 · Correct the gRPC revocation measurements

`research/isolation/cheri.md:132–134`. The paper reports throughput losses of 12.82% for Reloaded and 12.88% for Cornucopia, statistically indistinguishable. The 0.3 ms Reloaded figure is mean time with application threads stopped. At the 99.9th percentile, gRPC latency with Reloaded was still about 9.6 times the baseline. Give each throughput result its own value and label the pause statistic so it can be used correctly for the workstation latency question. [Cornucopia Reloaded, §5.3](https://www.microsoft.com/en-us/research/uploads/prod/2024/02/revocation3-paper.pdf#page=11)

### P3 · Make the build-slot instruction usable

`handoff.md:75–76` asks the next researcher to obtain an Orchestrator slot before a local `rustc` build. This is the only mention of an Orchestrator in the repository. The experiment README already gives the direct build command. Remove the prerequisite for an ordinary local run or, if it applies to a particular shared host, name that host and link the way to request a slot. [Revocation experiment instructions](../experiments/revocation/README.md)
