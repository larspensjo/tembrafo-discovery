# seL4 (R06)

seL4 is an L4-family microkernel in which every kernel object is reached
through a **capability** held in kernel-managed storage, and whose
implementation is formally verified against an abstract specification.
[Klein et al. (SOSP 2009)][sosp09] · [Klein et al. (ACM TOCS 2014)][tocs14]
This note records primary-source findings for R06. The
[isolation overview](research.md) compares seL4 with the other isolation
systems, and the [application note](application.md) records what it changes
for Tembrafo. Timing channels and time protection belong to R25 and are not
covered here.

Project status (checked 2026-12-03): seL4 17.0.0 was released on 2026-10-30
by the seL4 Foundation ([Reference Manual 17.0.0][manual17]).

## What the proofs establish

- **Functional correctness** ([TOCS 2014, §4][tocs14]). The C
  implementation refines the abstract specification, so under the proof's
  assumptions the kernel never crashes and never has undefined behaviour
  (§4.8). The proof covers the C code of a verified configuration, not the
  whole kernel. In 2009 it covered the 8,700 lines of C, while the 600 lines
  of assembly, the compiler, boot code, cache management and hardware were
  assumed correct ([SOSP 2009, abstract, §1][sosp09]). It holds only for the
  [configurations listed below](#outside-the-verified-boundary): the SMP
  kernel is unverified, and the MCS kernel's C proof is complete only on
  RISC-V ([roadmap][sel4-roadmap]). On some architectures binary verification
  carries the proof down to the compiled kernel and removes the compiler
  from the trusted base (TOCS §4.7). Functional correctness alone says
  nothing about authority; separate theorems do.
- **Integrity and authority confinement** ([Sewell et al. (ITP 2011)][itp11] ·
  [TOCS 2014, §5.2][tocs14]). A policy is a graph of labels whose edges are
  access rights (Receive, SyncSend, AsyncSend, Reset, Grant, Write, Read,
  Control). Authority confinement proves that the authority present in the
  system never exceeds the policy across any kernel transition. Integrity
  bounds which memory and kernel state a subject can change. Three
  conditions shape what the theorems can express:
  - A well-formed policy has "no Grant authority between separate labels"
    (§5.2): Grant hands over authority, so components connected by Grant
    count as one label. The ITP paper calls the resulting bounds "relatively
    coarse" (§4.3).
  - The conditions constrain only the executing, untrusted subject. "Trusted
    subjects may have more authority than allowed for authority confinement,
    but can be verified separately" (§5.2).
  - The code-level proof took 7.4 person-months and 10,500 lines of
    Isabelle, reusing the functional-correctness invariants (§5.2.3).
- **Confidentiality** ([Murray et al. (IEEE S&P 2013)][sp13] ·
  [TOCS 2014, §§5.3–5.4][tocs14]). The kernel enforces a nonleakage
  property between partitions of its domain scheduler, covering storage
  channels and logical time. The initial state must have "all non-timer
  interrupts disabled", so drivers poll. Fine-grained hardware timing is not
  covered, and the authors name known covert channels outside the theorem
  (§5.4). The project states that confidentiality "holds between security
  domains of seL4's domain scheduler, not between arbitrary threads"
  ([proofs page][sel4-proofs], checked 2026-12-03).
- **What type safety could have covered** ([TOCS 2014, §4.9][tocs14]). The
  authors sort the proof's invariants into four classes: low-level memory,
  typing, data-structure and algorithmic. "The first two categories could be
  covered in part by a type-safe language", but seL4's typing invariants
  depend on context and value ranges and are "stronger than those one would
  expect from a standard programming language type system". Data-structure
  invariants such as list back-links break temporarily inside functions.
  Algorithmic invariants took most of the effort; examples include the
  safety of deleting objects through the derivation tree and the rule that
  a reply capability implies a waiting caller. Refinement statements were at
  most 20% of the first-stage effort.
- **Effort and cost of change.** The 2009 proof cost about 20 person-years,
  of which 11 were seL4-specific ([SOSP 2009, §5.2][sosp09]). Adding reply
  capabilities after the first refinement cost about one person-year, "17%
  of the original proof effort", while adding a simple system call cost
  under 0.25 person-months ([TOCS 2014, §7.4][tocs14]).

## Outside the verified boundary

On every architecture the proofs assume about 340 lines of hand-written
assembly, about 1,200 lines of boot code, cache and TLB management and the
hardware ([assumptions page][sel4-assumptions], checked 2026-12-03 ·
[TOCS 2014, §4.8][tocs14]). The conditions for the kernel's consistent view of
memory are argued rather than proved: "the proof is not from first
principles". Further limits:

- **DMA.** The proof assumes "that the CPU and MMU are the only devices that
  access memory directly". Ordinary user-level drivers cannot break kernel
  security, but "drivers for DMA enabled devices can and must be formally
  verified for the proof to carry over".
- **IOMMU.** "None of our verified configurations take into account address
  translation for devices (System MMU or IOMMU)"
  ([verified configurations][sel4-configs], docs commit `97021d2`).
- **Multicore.** The SMP kernel uses a big lock and is unverified;
  verification of a static multikernel is in progress
  ([FAQ][sel4-faq], checked 2026-12-03), with a roadmap target of Q3 2028
  ([roadmap][sel4-roadmap]).
- **System setup.** The security theorems hold only if the system is
  configured according to the policy (TOCS §5.4). A verified capDL
  initialiser exists only for some configurations.

Verified properties differ by architecture
([verified configurations][sel4-configs], checked 2026-12-03):

| Configuration | Verified properties | Excluded from verification |
| --- | --- | --- |
| ARM (AArch32) | Functional correctness with fastpath; integrity; confidentiality; binary correctness; capDL initialiser | FPU, hypervisor mode (see ARM_HYP) |
| ARM_HYP (AArch32, kernel in EL2) | Functional correctness with fastpath only | FPU |
| AArch64 | Functional correctness with fastpath; integrity; confidentiality | — |
| RISCV64 | Functional correctness without fastpath; integrity; confidentiality | FPU, hypervisor mode |
| **X64** | **"C-level functional correctness, no fast path"** | VT-x; IOMMU; more than one core |

The x86-64 exclusions come from the 17.0.0 build files: the verified build
sets one core (`KernelMaxNumNodes 1`), and both `KernelIOMMU` and `KernelVTX`
depend on `NOT KernelVerificationBuild` ([x86-config.cmake][sel4-x86cfg] ·
[X64_verified.cmake][sel4-x64ver]). That build file also turns the fastpath
on, while the documentation and the 17.0.0 release notes exclude it from the
x64 proof; the proof build settings were not checked.

The 17.0.0 release notes show where defects remain
([release notes][sel4-17]):

- An x86 kernel crash "triggered by any thread", caused by user-controlled
  flags surviving kernel entry, affected "x86_64 and ia32, including verified
  configurations". Entry code and hardware behaviour lie outside the proof.
- On unverified IOMMU configurations, "VT-d unmap operations did not
  invalidate the IOMMU caches correctly", and I/O page-table unmap did not
  require the final capability. "Devices could keep DMA access to unmapped
  and reallocated memory." All previous versions were affected.

The project reports no functional-correctness defects in verified code since
2009, but "small defects in every class of unverified code"
([proofs page][sel4-proofs]).

## Capabilities: delegation, revocation and reuse

- **Delegation** ([Reference Manual 17.0.0, §§3.1, 4.2][manual17]). `Mint`
  derives a capability with fewer rights, a new guard or a badge; `Copy`,
  `Move`, `Mutate` and `Rotate` manage slots. Requested rights above the
  source's are "silently downgraded" (§3.1.4). A badge cannot be removed or
  changed once set, so a server can identify which client capability was
  used (§4.2.1). Capabilities travel in IPC messages only over an endpoint
  capability with the Grant right, and "the sender retains access" (§4.2.2).
- **Capability derivation tree** (§3.1.5). The kernel records derivations
  made by `Retype`, `Mint`, `Copy` and `Mutate`, using two words per
  capability and no other metadata ([Elkaduwe et al. (IIES 2008)][iies08],
  workshop). `Revoke` "is equivalent to calling `seL4_CNode_Delete()` on each
  derived child", and deleting the last capability to an object destroys it
  (§3.2). Revoking a page table unmaps frames but does not revoke their
  capabilities.
- **Allocating from and resetting untyped memory** (§2.4.1). The kernel
  keeps a watermark of how much of an untyped region has been allocated.
  While objects in the region exist, a further `Untyped_Retype` allocates
  new objects at the watermark and succeeds if space remains; it fails with
  `seL4_NotEnoughMemory` otherwise. Only when every child capability is gone
  does the first retype reset the watermark, zero the whole region and reuse
  the previously allocated bytes ([`untyped.c` at 17.0.0, lines 170–210][sel4-untyped]).
  To reuse a region, user code revokes the original untyped capability,
  removing all its children. The `seL4_RevokeFirst` condition in Table 3.2
  applies to deriving copies of an untyped capability that has children,
  not to retyping it. A chain of proved invariants makes the no-children
  check sufficient for reset: no derivation-tree children implies no live
  objects in the region ([TOCS 2014, §4.9][tocs14]).
- **Cost.** Object initialisation, revocation and destruction are the
  kernel's unbounded operations. They are preemptible: progress is stored in
  the object or in a "zombie" capability, and another thread invoking the
  object continues the work ([TOCS 2014, §3.4][tocs14]). Revoking a badge
  must abort pending IPCs that use it (§6.2). The sources read give no
  per-operation revoke latency; the cost grows with the number of derived
  capabilities and cascading destroys. Whole-kernel worst-case analysis on a
  KZM board (ARM1136, 532 MHz) computed 436 µs for system-call entry
  against 81 µs observed, and 481 µs worst-case interrupt latency against
  95 µs observed (§6.2, Table II).
- **IPC.** The verified fastpath took 227 cycles one way on the ARM1136
  (TOCS §7.1). The project's benchmark page, generated 2026-12-03, reports
  x86-64 fastpath builds (not the verified x64 configuration), with client
  and server in different address spaces on one core
  ([performance page][sel4-perf]):

  | CPU | Kernel options | IPC call | IPC reply |
  | --- | --- | --- | --- |
  | Core i7-4770 (Haswell), 3.4 GHz | Default, Meltdown mitigation on | 785 cycles | 646 cycles |
  | Core i7-6700 (Skylake), 3.4 GHz | Meltdown mitigation off | 745 cycles | 597 cycles |

  RedLeaf measured 834 cycles for seL4 synchronous IPC on a Haswell Xeon
  ([RedLeaf findings](research.md#evaluation-hardware-and-baselines-1)).

## Drivers and DMA

- **Driver authority** ([Reference Manual 17.0.0, §8][manual17]). Drivers
  run at user level. Interrupts arrive as notifications through IRQ handler
  capabilities, x86 I/O ports through `IOPort` capabilities covering
  non-overlapping ranges, and DMA through IOMMU objects.
- **Device translation: Intel VT-d on x86, SMMUv2 on Arm** (§§8.2.3,
  8.3.1). On x86, "seL4 provides support for the IOMMU on Intel x86-based
  platforms" through `IOSpace` and `IOPageTable` objects, and faulting DMA
  transactions "are simply aborted". On Arm, seL4 provides an API for the
  Arm System MMU version 2.0 through stream-ID and context-bank
  capabilities ([I/O chapter source][sel4-io]). Neither is part of a
  verified configuration, and the 17.0.0 stale-IOMMU fix applied to "x86
  with `KernelIOMMU` and Arm with SMMU (unverified)"
  ([release notes][sel4-17]). On x86 the 17.0.0 source describes
  `KernelIOMMU` as "IOMMU support for VT-d enabled chipset" and contains an
  Intel VT-d driver but no AMD IOMMU driver
  ([x86-config.cmake][sel4-x86cfg]). The boot code accepts AMD and Intel
  CPUs ([boot_sys.c][sel4-boot]).
- **One mapping per frame capability** (§§7.3, 8.2.3). A page capability
  "can be mapped into either a VSpace or an IOSpace but never into both at
  the same time". The limit applies to the capability, not to the physical
  frame. To share a page, its capability "must first be duplicated", and
  each copy is mapped separately. Separate copies of one frame's capability
  can therefore hold a CPU mapping and an I/O mapping at once. A driver
  comparison must count every copy that can keep a shared DMA buffer
  mapped.
- **No virtual machines on AMD.** The Microkit manual states that "AMD-V is
  (at this time) not supported by seL4" and that x86-64 guests get one
  virtual CPU ([Microkit 2.4.0 manual][microkit]).
- **sDDF** ([Heiser et al., sDDF design, release 0.7][sddf], technical
  report). Each device gets a driver component, with virtualisers that
  multiplex clients and copiers between shared-memory queues. In the current
  design "drivers are trusted", virtualisers and copiers are trusted, and
  "the device hardware is (currently) trusted". Untrusted drivers would
  require encrypted data, accepting denial of service, and devices that are
  not DMA-capable or are confined by IOMMU mappings that the virtualiser
  manages. On an i.MX8M Mini (Cortex-A53, 1.8 GHz) with Gigabit Ethernet,
  sDDF reached wire speed at 60% CPU on one core, while Linux saturated the
  CPU just above 600 Mb/s.
- **LionsOS** ([Heiser et al., arXiv:2501.06234v2][lionsos], preprint).
  LionsOS builds on Microkit, which always uses the unverified MCS kernel.
  Virtualisers translate buffer references to physical or IOMMU addresses.
  Keeping policy-independent state in shared memory "makes it easy to
  restart a failed component"; the preprint demonstrates switching a policy
  at run time, not recovery from a driver crash. On an Intel Xeon W-1250
  (3.3 GHz, X550 10 GbE, hyperthreading and turbo off) against Linux 6.6.15,
  LionsOS kept about 20% CPU to spare where Linux saturated at 4 Gb/s. Reusing
  a Linux driver in a virtual machine took "a few weeks" per device class but
  adds access latency.

## Adoption and maintenance

- **Deployment evidence.** In DARPA's HACMS programme a red team was given
  root in the camera VM of Boeing's Unmanned Little Bird, and the compromise
  stayed contained. The proof was then current on ARMv7
  ([Klein et al. (CACM 2018)][cacm18]).
- **Usability.** The LionsOS authors write that seL4 "is not widely
  deployed", call it the "assembly language of operating systems", and report
  seL4-based projects "apparently abandoned" for lack of expertise
  ([LionsOS, §1][lionsos]).
- **Rust.** "seL4 officially supports the use of Rust in userspace"; the
  kernel stays in C ([Rust support][sel4-rust]). The `rust-sel4` crates are
  not yet on crates.io and support every kernel configuration except 32-bit
  x86 ([rust-sel4][rust-sel4]).
- **CHERI.** An experimental CHERI-seL4 port exists but is unverified and
  not upstream ([CHERI note](cheri.md#guarantees-and-where-they-come-from)).

## Sources

- Gerwin Klein et al. (SOSP 2009). [seL4: Formal Verification of an OS
  Kernel][sosp09].
- Gerwin Klein, June Andronick, Kevin Elphinstone, Toby Murray, Thomas
  Sewell, Rafal Kolanski and Gernot Heiser (ACM TOCS 32(1), 2014).
  [Comprehensive Formal Verification of an OS Microkernel][tocs14].
- Thomas Sewell, Simon Winwood, Peter Gammie, Toby Murray, June Andronick and
  Gerwin Klein (ITP 2011). [seL4 Enforces Integrity][itp11].
- Toby Murray et al. (IEEE S&P 2013). [seL4: from General Purpose to a Proof
  of Information Flow Enforcement][sp13].
- Dhammika Elkaduwe, Philip Derrin and Kevin Elphinstone (IIES 2008,
  workshop). [Kernel design for isolation and assurance of physical
  memory][iies08].
- Gerwin Klein et al. (CACM 61(10), 2018). [Formally Verified Software in
  the Real World][cacm18].
- Gernot Heiser et al. [sDDF design, release 0.7][sddf] (technical report)
  and [LionsOS: Fast, Secure, Adaptable][lionsos] (arXiv:2501.06234v2,
  preprint).
- seL4 Foundation documentation, checked 2026-12-03: [Reference Manual
  17.0.0][manual17], [17.0.0 release notes][sel4-17], [verified
  configurations][sel4-configs], [verification assumptions][sel4-assumptions],
  [proofs][sel4-proofs], [FAQ][sel4-faq], [roadmap][sel4-roadmap],
  [performance][sel4-perf], [Microkit 2.4.0 manual][microkit], [Rust
  support][sel4-rust], [rust-sel4][rust-sel4]. Kernel source at tag 17.0.0:
  [x86-config.cmake][sel4-x86cfg], [X64_verified.cmake][sel4-x64ver],
  [boot_sys.c][sel4-boot].

[sosp09]: https://www.sigops.org/s/conferences/sosp/2009/papers/klein-sosp09.pdf
[tocs14]: https://trustworthy.systems/publications/nicta_full_text/7371.pdf
[itp11]: https://sel4.systems/Research/pdfs/sel4-enforces-integrity.pdf
[sp13]: https://sel4.systems/Research/pdfs/sel4-from-general-purpose-to-proof-information-flow-enforcement.pdf
[iies08]: https://www.trustworthy.systems/publications/nicta_full_text/848.pdf
[cacm18]: https://trustworthy.systems/publications/full_text/Klein_AKMHF_18.pdf
[sddf]: https://trustworthy.systems/projects/drivers/sddf-design.pdf
[lionsos]: https://arxiv.org/abs/2501.06234v2
[manual17]: https://github.com/seL4/seL4/releases/download/17.0.0/seL4-manual-17.0.0.pdf
[sel4-17]: https://docs.sel4.systems/releases/sel4/17.0.0
[sel4-configs]: https://docs.sel4.systems/projects/sel4/verified-configurations
[sel4-assumptions]: https://sel4.systems/Verification/assumptions.html
[sel4-proofs]: https://sel4.systems/Verification/proofs.html
[sel4-faq]: https://sel4.systems/About/FAQ.html
[sel4-roadmap]: https://sel4.systems/roadmap.html
[sel4-perf]: https://sel4.systems/About/Performance/
[microkit]: https://docs.sel4.systems/projects/microkit/manual/2.4.0/
[sel4-rust]: https://docs.sel4.systems/projects/rust/
[rust-sel4]: https://github.com/seL4/rust-sel4
[sel4-x86cfg]: https://github.com/seL4/seL4/blob/17.0.0/src/arch/x86/config.cmake
[sel4-x64ver]: https://github.com/seL4/seL4/blob/17.0.0/configs/X64_verified.cmake
[sel4-boot]: https://github.com/seL4/seL4/blob/17.0.0/src/arch/x86/kernel/boot_sys.c
[sel4-untyped]: https://github.com/seL4/seL4/blob/17.0.0/src/object/untyped.c#L170-L210
[sel4-io]: https://github.com/seL4/seL4/blob/17.0.0/manual/parts/io.tex
