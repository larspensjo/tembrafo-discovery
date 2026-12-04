# CHERI (R09)

CHERI (Capability Hardware Enhanced RISC Instructions) extends an instruction
set so that pointers become hardware **capabilities**: tagged, bounded,
permission-carrying references that software can narrow but not forge or
widen. [Woodruff et al. (ISCA 2014)][isca14] · [CHERI ISA v9 (2023), §§1–3][isav9]
This note records primary-source findings for R09 and a short map entry on
hardware memory tagging. The [isolation overview](research.md) compares
CHERI with the other isolation systems, and the
[application note](application.md) records what it changes for Tembrafo.

The workstation in the [lab inventory](../../environment.md) has no CHERI
hardware. CHERI-x86-64 is "a sketch application of CHERI to the Intel x86-64
architecture" that "has not been implemented" ([ISA v9, §1.2.3][isav9]).

## Guarantees and where they come from

- **Hardware (ISA v9, §§2.3–3.6).**
  - *Tags and provenance (§2.3.1).* Every capability-sized word in registers
    and memory carries a hidden one-bit tag. A data store to that word
    atomically clears the tag. A valid capability can only be derived from
    another valid capability.
  - *Monotonicity (§2.3.4).* Guarded manipulation stops ordinary
    instructions from widening bounds or adding permissions. The two
    deliberate exceptions, sealed-capability invocation and exception
    delivery, transfer control to trusted code.
  - *Format (§3.5.4).* The 128-bit CHERI Concentrate format holds a 64-bit
    address, 16 permission bits (12 architectural, 4 software-defined), an
    18-bit object type for sealing and 27 bits of compressed bounds.
    Allocations under 4 KiB need no extra alignment.
  - *Deterministic protection (§1.3).* CHERI avoids "short random numbers or
    truncated cryptographic hashes that can be leaked and reinjected".
  - *Scope (§2.3.13).* "Capabilities are within rather than between address
    spaces." The MMU remains, and page-table bits control whether a page may
    hold capabilities.
- **Formal ISA proofs** ([Nienhuis et al. (IEEE S&P 2020), §V][formal20]).
  For the L3 model of **CHERI-MIPS** (not Morello or CHERI-RISC-V), Isabelle
  proofs establish per-instruction properties, reachable capability
  monotonicity and a compartment-isolation property (Theorems 9–11). The
  proofs took 33K lines of Isabelle/HOL (16K generated) and about three
  person-years of the project's roughly 120. They do not cover the hardware
  implementation or system software, nor timing and power side channels
  (§I). The proof work found a CheriBSD vulnerability that leaked an
  unsealed data capability through an exception after `CCallFast`.
- **Software.**
  - *Bounds come from software.* "In practice, most bounds originate in the
    userspace language runtime or compiler-generated code"
    ([ISA v9, §2.3.2][isav9]). CheriABI does not narrow bounds to struct
    members, for compatibility with `container_of`
    ([Davis et al. (ASPLOS 2019), §6][cheriabi19]).
  - *The kernel acts on the caller's authority.* Under CheriABI the kernel
    dereferences user pointers through the capability the caller passed
    rather than its own authority. Swapping loses tags, so the kernel records
    them on page-out and rederives capabilities on page-in (§3).
  - *Temporal safety is a software service* built on tags (see
    [revocation](#revocation-and-temporal-safety)).
  - *Boot.* Firmware receives root capabilities with full authority at reset
    ([ISA v9, §3.6][isav9]).

CHERI capabilities differ from seL4's kernel object capabilities. CHERI
keeps capabilities in ordinary tagged memory and enforces them on every load,
store and jump inside one address space. seL4 keeps capabilities in
kernel-managed storage and checks them when a system call invokes them
([ISCA 2014, §3][isca14] · [seL4 note](sel4.md)). An experimental CHERI-seL4
port gives native tasks "spatial safety, but not temporal safety or
compartmentalisation" and "is not formally verified or upstream yet"
([Cambridge CHERI-seL4 page][cheri-sel4], checked 2026-12-03).

## Trusted base

| Component | Position | Source |
| --- | --- | --- |
| Compiler | Outside the TCB for *isolating* untrusted code: CHERI assumes the attacker runs arbitrary machine code. The compiler still sets most bounds, so a program's own memory safety depends on it. | [ISA v9, §§9.4, 2.3.2][isav9] |
| Kernel | Inside: "This places the kernel within the trusted computing base (TCB) of the process." | [CheriABI, §4][cheriabi19] |
| Allocator and revoker | Inside: revocation needs "extraordinary privilege" over all user memory, register files and kernel structures. | [Cornucopia, §IV][cornucopia20] |
| Compiler-inserted revocation barriers | Untrusted: "in the context of revocation the compiler-generated code must be treated as untrusted". | [ISA v9, §2.3.16][isav9] |
| Firmware and boot | Receives root capabilities at reset. | [ISA v9, §3.6][isav9] |
| DMA-capable devices | Not mediated by capabilities: "nothing about the CHERI ISA implies that device memory access would be constrained by capabilities". Process integrity still depends on them. Clearing tags on DMA writes "preserves the integrity of capabilities themselves, but does not preserve the integrity of data pointed to by capabilities". Two cases follow. With unconfined DMA, the devices and the software that programs them must be trusted. A configured IOMMU narrows that trust to the IOMMU and the software that owns it, which enforce the boundary per page, with IOTLB revocation "typically asynchronous". | [ISA v9, §3.11.4][isav9] · [Markettos et al. (HASP 2020), §§6.2, 7.1][cheri-dma] |
| Microarchitecture | Outside the proofs. | [Nienhuis et al., §I][formal20] |

## Delegation, compartments and cost

Delegation is unprivileged: any holder can derive a narrower capability.
Sealing turns a capability into an opaque token that only a holder of the
matching unseal authority can use, which supports object-capability
invocation between compartments ([ISA v9, §§2.3.6–2.3.8][isav9]).

| Measurement | Hardware and baseline | Result |
| --- | --- | --- |
| Domain crossing ([Watson et al. (IEEE S&P 2015), §VI.B][oakland15]) | CHERI-MIPS on FPGA, 100 MHz, in-order; memcpy sandbox, zero payload | Function call 12 cycles; `libcheri` invoke 632; process sandbox about 41,000 (pipe) or 33,000 (pipe + shared memory). Software exception handlers partly implemented `CCall`/`CReturn`. |
| Hardware area ([ISCA 2014, §9][isca14]) | FPGA, CHERI vs. BERI | 32% more logic elements; maximum clock 8.1% lower (102.54 vs. 110.84 MHz) |
| Spatial safety, C ([CheriABI, §5.2][cheriabi19]) | CHERI-MIPS on Stratix IV FPGA at 100 MHz; MIPS baseline | PostgreSQL `initdb` 6.8% slower; system calls from 3.4% slower (`fork`) to 9.8% faster (`select`) |
| Spatial safety, C ([UCAM-CL-TR-986 (2023), §4.3][morello-perf], tech report) | FPGA-adapted Morello; SPECint 2006 *train*; non-capability code on Morello | 28.01% geometric mean overhead on the shipped design; 14.97% with a benchmark ABI; modelled 1.8–3.0% for an optimised design. The authors warn the prototype is not "a good predictor" of production overheads. |
| Spatial safety, Rust ([Harris et al. (ECOOP 2023), §§4–5][rust-morello], experience paper) | Morello silicon; 19 benchmark suites; hybrid-mode Rust with compiler bounds checks | 39% geometric mean overhead. The port keeps `usize` at 64 bits (address only) and splits pointer width from pointer range. Code that carries pointers in `usize` breaks. `unsafe` Rust also gets hardware bounds. |

## Revocation and temporal safety

CHERI has no single revoke instruction. Temporal safety comes from the
allocator and kernel: freed memory waits in **quarantine**, a shadow bitmap
marks it, and a **sweep** clears every capability that points into it before
the memory is reused.

- **CHERIvoke** ([Xia et al. (MICRO 2019), §§3.3, 5–6][cherivoke19]). The
  sweep covers the heap, stacks, register files and globals. The authors
  sweep core dumps on an Intel Core i7-7820HK, so the figures are a
  pessimistic emulation rather than CHERI hardware. On a SPEC CPU2006 subset
  plus ffmpeg against dlmalloc, a 25% quarantine target gave **4.7%**
  average time and **12.5%** memory overhead (worst case 51% and 35%). The
  threat model is "a non-malicious programmer"; compartment revocation is out
  of scope.
- **Cornucopia** ([Filardo et al. (IEEE S&P 2020)][cornucopia20]). A
  concurrent sweep uses page-table capability-dirty tracking. On a dual-core
  50 MHz CHERI-MIPS FPGA running SPEC CPU2006 *ref* with snmalloc and
  CheriABI as baseline, the geometric-mean overhead was **5.8%** sequential
  and **1.9%** with the sweep offloaded to the second core (omnetpp worst:
  26.2% and 8.9%; §VII.C). Three limits matter for an OS:
  - *Kernel-held pointers (§IV.A).* The revoker does not scan kernel memory.
    It holds all threads at the system-call boundary and runs per-subsystem
    code for pointers the kernel "hoards". For asynchronous I/O, "the aio
    handler also cancels associated requests".
  - *Swap (§X.D).* Efficient sweeping of swapped-out pages is future work.
  - *Granularity (§X.G).* It only separates the TCB's capabilities from
    the application's. "New (architectural) mechanisms must be developed to
    enable revocation to selectively undo delegations outside the TCB."
- **Cornucopia Reloaded** ([Filardo et al. (ASPLOS 2024)][reloaded24]). A
  per-page capability load barrier, present in Morello and CHERI-RISC-V,
  compares a page-table bit with a per-core generation bit, trapping loads
  from pages not yet swept (§4.1). On Morello silicon (4 cores, 2.5 GHz),
  with the same binary without revocation as baseline:
  - *SPEC CPU2006 INT (§5.1).* Worst cases were xalancbmk at 29.4% and
    omnetpp at 23.1%, slightly below Cornucopia.
  - *gRPC QPS (§5.3).* Throughput fell 12.82% ± 0.16% with Reloaded and
    12.88% ± 0.16% with Cornucopia, which is not a statistically
    significant difference. The mean time with application threads stopped
    per revocation fell from 8.7 ± 0.8 ms (Cornucopia) to 0.3 ± 0.1 ms
    (Reloaded), estimated from separate probed runs. Reloaded's cumulative
    fault handling added 6 ± 3 ms per revocation (range 0.3–39 ms). Tail
    latency still grew. At the 99th percentile Reloaded doubled the baseline
    (2.0 ± 0.3×) against 3.5 ± 0.9× for Cornucopia. At the 99.9th
    percentile both reached about ten times the baseline (9.6 ± 0.1× and
    9.9 ± 0.4×). The authors suspect revoker threads competing for CPU and
    the allocator shim blocking when quarantine is over twice full. The
    multi-threaded stop-the-world median was 323 µs (§5.4). On Morello,
    Cornucopia's median pauses reached 30 ms (§3.1).
  - *Kernel hoards (§4.4).* Revocation still stops all threads, completes or
    aborts in-progress system calls and runs "bespoke logic" for each
    hoarding subsystem. The kernel "must scan all the pointers it holds on
    behalf of a user program".
- **CHERIoT** ([Amar et al. (MICRO 2023)][cheriot23]). An embedded variant
  adds a hardware load filter so that no capability to freed memory can
  reach a register, plus a background revoker. On a 28 nm Ibex core the load
  filter cost 4.5% more gates than a 16-entry PMP baseline, and adding the
  revoker brought the overhead to just under 10%.
- **Alternatives named in the ISA** ([ISA v9, §2.3.16][isav9]). The MMU can
  stop dereferences of a virtual range if the system never reuses virtual
  addresses. A trusted handler for sealed capabilities can interpret them as
  a table index plus a generation counter and revoke by bumping the counter.

## Drivers and DMA

- **The ISA does not constrain devices** ([ISA v9, §3.11.4][isav9]). The
  specification recommends that DMA writes strip tags, so only the CPU can
  introduce capabilities, and that only trustworthy DMA engines handle
  capabilities. "Capabilities held by devices will require additional work
  to locate or revoke, and will likely require awareness of the specific
  device."
- **An IOMMU is still required** ([Markettos et al. (HASP 2020)][cheri-dma],
  workshop position paper). Clearing tags on DMA writes "preserves the
  integrity of capabilities themselves, but does not preserve the integrity
  of data pointed to by capabilities" (§6.2). Since a device can issue
  arbitrary addresses, "we would still need an IOMMU" or an equivalent table
  (§9.1). The paper notes that IOMMUs protect only pages and that slow IOTLB
  invalidation is typically made asynchronous, which "can open up a temporal
  vulnerability" (§7.1).
- **CHERI-aware DMA checking** ([Cheng et al. (ISCA 2025)][capchecker25]).
  CapChecker checks accelerator requests against CHERI capabilities. On
  MachSuite HLS accelerators with a Flute CHERI-RISC-V core, simulated
  bare-metal with Verilator for a VCU118 FPGA, it cost **1.4%** on average
  against CHERI-unaware accelerators. Its threat model assumes "the OS
  kernel, driver and hardware components are all trustworthy" and excludes
  GPUs (§4.1).
- **Sub-page MMIO for user-level drivers** ([Doku et al., CAPIO,
  arXiv:2512.16957][capio25], preprint). On Morello, capabilities expose
  device registers below page granularity to a user-level e1000e driver,
  reducing UDP latency by up to 46% in a microbenchmark and application TCP
  latency by up to 19% against kernel networking (§5). The preprint does not
  say how device DMA steered by user-written descriptors is confined.

## Hardware status (checked 2026-12-03)

- **Morello** is prototype silicon: four cores at 2.5 GHz
  ([Reloaded, §2.1][reloaded24]). Its performance report warns against
  extrapolating overheads ([TR-986][morello-perf]).
- **CHERI-RISC-V**: the latest `riscv/riscv-cheri` release,
  `v0.9.11-ar20261202` (2026-12-02), addresses Architecture Review Committee
  feedback and defers `Zylg` "out of the v1.0 ratification package", so v1.0
  was not yet ratified on 2026-12-03. [Release notes][riscv-cheri-rel]
- **CHERI-x86-64**: unimplemented sketch ([ISA v9, §1.2.3][isav9]).

## Hardware memory tagging (map entry)

Memory tagging detects many spatial and temporal errors with small secret
tags. CHERI enforces bounds and provenance deterministically. Neither
constrains DMA by itself.

- **Arm MTE** ([Arm whitepaper][arm-mte]). Four bits of tag per 16 bytes of
  memory; detection is probabilistic, and MTE "does not address algorithmic
  vulnerabilities or malicious software".
- **Apple Memory Integrity Enforcement** (vendor claims). Apple combines
  typed secure allocators with Enhanced MTE in synchronous mode and states
  that EMTE requires knowing a region's tag to reach untagged memory from a
  tagged region ([Apple Security Research, 2025-09-09][apple-mie]). The
  Platform Security guide lists MIE on "A19 and M5 processors or later"
  ([Apple Platform Security][apple-guide], checked 2026-12-03). Apple names
  intra-allocation overflows as a remaining gap.
- **x86 ChkTag** (vendor claims). AMD announced on 2025-10-13 that the x86
  Ecosystem Advisory Group "introduced ChkTag, a unified memory tagging
  specification", that ChkTag-enabled software stays compatible with
  processors lacking it, and that the full specification was expected later
  that year ([AMD blog][amd-eag]). A Linux kernel patch posted on 2026-03-10
  states that "ChkTag will use 4-bit tags" ([LKML][lkml-lam]). No published
  specification or shipping silicon was found on 2026-12-03, so the
  workstation cannot be assumed to support it.

## Sources

- Jonathan Woodruff et al. (ISCA 2014). [The CHERI capability model:
  Revisiting RISC in an age of risk][isca14].
- Robert N. M. Watson et al. (IEEE S&P 2015). [CHERI: A Hybrid
  Capability-System Architecture for Scalable Software
  Compartmentalization][oakland15].
- Robert N. M. Watson et al. (2023). [Capability Hardware Enhanced RISC
  Instructions: CHERI Instruction-Set Architecture (Version 9)][isav9],
  UCAM-CL-TR-987 (technical report).
- Brooks Davis et al. (ASPLOS 2019). [CheriABI: Enforcing Valid Pointer
  Provenance and Minimizing Pointer Privilege in the POSIX C Run-time
  Environment][cheriabi19].
- Kyndylan Nienhuis et al. (IEEE S&P 2020). [Rigorous engineering for
  hardware security: Formal modelling and proof in the CHERI design and
  implementation process][formal20] (author copy).
- Hongyan Xia et al. (MICRO 2019). [CHERIvoke: Characterising Pointer
  Revocation using CHERI Capabilities for Temporal Memory Safety][cherivoke19].
- Nathaniel Wesley Filardo et al. (IEEE S&P 2020). [Cornucopia: Temporal
  Safety for CHERI Heaps][cornucopia20].
- Nathaniel Wesley Filardo et al. (ASPLOS 2024). [Cornucopia Reloaded: Load
  Barriers for CHERI Heap Temporal Safety][reloaded24].
- Saar Amar et al. (MICRO 2023). [CHERIoT: Complete Memory Safety for
  Embedded Devices][cheriot23].
- A. Theodore Markettos et al. (HASP 2020, workshop). [Position Paper:
  Defending Direct Memory Access with CHERI Capabilities][cheri-dma].
- Cheng et al. (ISCA 2025). [Adaptive CHERI Compartmentalization for
  Heterogeneous Accelerators][capchecker25].
- Doku et al. (arXiv:2512.16957v1, preprint, December 2025). [CAPIO][capio25].
- Robert N. M. Watson et al. (2023). [Early performance results from the
  prototype Morello microarchitecture][morello-perf], UCAM-CL-TR-986
  (technical report).
- Sarah Harris, Simon Cooksey, Michael Vollmer and Mark Batty (ECOOP 2023,
  experience paper). [Rust for Morello: Always-on memory safety, even in
  unsafe code][rust-morello].
- Vendor and project pages, checked 2026-12-03: [Cambridge CHERI-seL4][cheri-sel4],
  [riscv-cheri releases][riscv-cheri-rel], [Arm MTE whitepaper][arm-mte],
  [Apple MIE blog][apple-mie], [Apple Platform Security guide][apple-guide],
  [AMD x86 EAG anniversary blog][amd-eag], [LKML LAM patch cover
  letter][lkml-lam].

[isca14]: https://www.cl.cam.ac.uk/research/security/ctsrd/pdfs/201406-isca2014-cheri.pdf
[oakland15]: https://www.cl.cam.ac.uk/research/security/ctsrd/pdfs/201505-oakland2015-cheri-compartmentalization.pdf
[isav9]: https://www.cl.cam.ac.uk/techreports/UCAM-CL-TR-987.pdf
[cheriabi19]: https://www.cl.cam.ac.uk/research/security/ctsrd/pdfs/201904-asplos-cheriabi.pdf
[formal20]: https://www.cl.cam.ac.uk/~pes20/cheri-formal.pdf
[cherivoke19]: https://www.cl.cam.ac.uk/~tmj32/papers/docs/xia19-micro.pdf
[cornucopia20]: https://www.cl.cam.ac.uk/research/security/ctsrd/pdfs/2020oakland-cornucopia.pdf
[reloaded24]: https://www.microsoft.com/en-us/research/uploads/prod/2024/02/revocation3-paper.pdf
[cheriot23]: https://cheriot.org/papers/2023-micro-cheriot-uarch.pdf
[cheri-dma]: https://www.cl.cam.ac.uk/~atm26/pubs/2020cheri-dma.pdf
[capchecker25]: https://www.cl.cam.ac.uk/~tmj32/papers/docs/cheng25-isca.pdf
[capio25]: https://arxiv.org/abs/2512.16957v1
[morello-perf]: https://www.cl.cam.ac.uk/techreports/UCAM-CL-TR-986.pdf
[rust-morello]: https://kar.kent.ac.uk/id/document/3433809
[cheri-sel4]: https://www.cl.cam.ac.uk/research/security/ctsrd/cheri/cheri-sel4.html
[riscv-cheri-rel]: https://github.com/riscv/riscv-cheri/releases/tag/v0.9.11-ar20261202
[arm-mte]: https://documentation-service.arm.com/static/624ea580caabfd7b3c13e23f
[apple-mie]: https://security.apple.com/blog/memory-integrity-enforcement/
[apple-guide]: https://support.apple.com/guide/security/sec8b776536b/web
[amd-eag]: https://www.amd.com/en/blogs/2025/amd-and-intel-celebrate-first-anniversary-of-x86-ecosys.html
[lkml-lam]: https://lkml.iu.edu/hypermail/linux/kernel/2603.1/05142.html
