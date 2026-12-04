# Isolation foundations

This note records primary-source findings for the Rust isolation systems:
Theseus (R07), RedLeaf (R08) and Asterinas (R10), plus Linux `rust_binder`
CVE records bearing on R10. Findings for the earlier foundations have their
own notes: [Singularity (R05)](singularity.md), [seL4 (R06)](sel4.md) and
[CHERI (R09)](cheri.md), which also holds a map entry on hardware memory
tagging. See the [application note](application.md) for Tembrafo
candidates, open questions and the bearing on the
[revocation model](../../experiments/revocation/README.md).

## Comparison of the foundation systems

| Dimension | [Singularity (R05)](singularity.md) | [seL4 (R06)](sel4.md) | [CHERI (R09)](cheri.md) |
| --- | --- | --- | --- |
| Isolation boundary | Software-isolated processes in one ring-0 address space; optional MMU protection domains | Separate address spaces; kernel object capabilities checked on every system call | Hardware capabilities inside an address space; the MMU still separates address spaces |
| Source of guarantees | Sing# type safety, install-time MSIL and channel-contract verification, sealed processes | Machine-checked proofs per verified configuration, covering the C code, not the assembly, boot code or SMP kernel: C-level functional correctness on single-core AArch32, AArch64, RISCV64 and x86-64 builds (fastpath excluded on RISCV64 and x86-64); integrity, authority confinement and confidentiality only on non-hypervisor AArch32, AArch64 and RISCV64; MCS C proof completed only on RISC-V | ISA enforcement of tags, bounds, permissions and sealing; Isabelle proofs of CHERI-MIPS ISA properties |
| Trusted base | HAL, kernel, runtime and garbage collector (48% of the kernel's unsafe code), Bartok compiler, verifier | Assembly, boot code, cache and TLB management, hardware, compiler where no binary proof exists, DMA-capable drivers | Kernel, allocator and revoker, firmware with root capabilities, hardware implementation |
| Revocation | No primitive; endpoint closure and process termination | `Revoke` deletes all derived capabilities, preemptibly; retype allocates past an untyped region's watermark while children exist, and the whole region is reset for reuse only once it has none | Quarantine and sweep (or a load barrier) run by a kernel revoker; kernel-held pointers need per-subsystem handling |
| Drivers and DMA | Driver SIPs with manifest-declared I/O ranges; DMA unprotected | User-level drivers; device translation for Intel VT-d on x86 and Arm SMMUv2, outside every verified configuration; no AMD IOMMU support | Capabilities do not constrain devices; DMA writes should strip tags; an IOMMU is still needed |
| Primary baselines | Athlon 64 (2006) against FreeBSD, Linux and Windows | ARM1136 (2009–2014); x86-64 benchmarks on Haswell and Skylake | CHERI-MIPS on FPGA; Morello prototype silicon |
| Status (2026-12-03) | Concluded; RDK 2.0 (2008) for academic use | 17.0.0 released 2026-10-30; active | Morello prototype; CHERI-RISC-V v1.0 not yet ratified; no x86 implementation |

## Comparison of the Rust systems

| Dimension | Theseus (R07, OSDI 2020) | RedLeaf (R08, OSDI 2020) | Asterinas (R10, ATC 2025) |
| --- | --- | --- | --- |
| Execution boundary | Single address space (SAS), single privilege level (SPL); runtime-linked crates ("cells") | SAS, ring 0; compiler- and IDL-enforced domains with private heaps and a shared `RRef` heap | Hardware-isolated user processes (MMU); single-address-space kernel split into `OSTD` (`unsafe` allowed) and safe services |
| Language / runtime guarantees | Rust safety + intralingual invariants (`MappedPages` 1:1 mappings, typed task lifecycle, DWARF unwinding, opaque exportation) | Rust safety + heap isolation, exchangeable types, single-owned/read-borrowed `RRef`, IDL-generated proxies and continuations | Rust safety + `OSTD` untyped memory (`UFrame`/`USegment` POD copies), sensitive/insensitive I/O filtering, safe policy injection (Inv. 1–10) |
| Verification | None in paper; ongoing plugin for innocuous vs. infectious `unsafe` | None; authors speculate `unsafe` code will eventually be verified | `KernMiri` dynamic UB testing on `ostd::mm` (134 tests, 145/145 `unsafe` blocks); separate Verus proofs in `vostd`; Converos model checking on concurrency modules |
| Hardware guarantees | MMU page flags and CPU exceptions; no address-space or ring isolation | None for isolation; relies on x86 traps for exceptions/interrupts | MMU (user isolation, kernel stack guard pages) and IOMMU (DMA and interrupt remapping) |
| Unsafe / TCB size | Paper: ~38K LoC Rust, 900 LoC asm, 72 `unsafe` blocks in 21/246 crates. ATC 2025 LCS audit: 43,978/70,468 LoC (62.4%), 54/171 crates | Paper: not reported. ATC 2025 LCS audit: 17,182/25,992 LoC (66.1%), 36/58 crates | ATC 2025 LCS audit: 10,571/75,285 LoC (14.0%); repo >100K LoC Rust |
| Drivers and DMA | Cells in SAS/SPL; `&T` over MMIO; VT-d code creates no I/O page tables | Safe domains calling trusted `unsafe` device crates (`ixgbe`, `nvme`); trusts devices in prototype; recovery tested only on in-memory `membdev` | Safe drivers over `IoMem`/`IoPort` and `DmaStream`/`DmaCoherent`; pinned source uses one global IOMMU page table and lacks IOTLB flush (`FIXME`) |
| Primary baseline | Rust-ported LMBench vs. Linux (Intel NUC); IPC fault recovery vs. MINIX 3 (QEMU) | Bare-metal CloudLab Haswell vs. Linux 4.8.4, DPDK, SPDK, seL4, LVDs | Single-core QEMU/KVM VM (i7-10700 host) vs. Linux 5.15 (`mitigations=off`, `hugepages=0`, PCID off) |
| Repo activity (2026-12-03) | Dormant (`1fbfe56`, last commit 2024-09-22) | Dormant (`7194295`, last commit 2022-05-09) | Active (`33c8792`, last commit 2026-12-03) |

## Theseus (R07)

Theseus minimizes **state spill** (state one component holds for another) and
uses an **intralingual** design matching the OS execution environment to
Rust's runtime model so the compiler can enforce OS invariants.
[Boos et al. (OSDI 2020), §§1, 3–4][theseus20]
Repository status: `theseus-os/Theseus` (`theseus_main`) had its last commit
on 2024-09-22 (`1fbfe56`, dormant for ~2 years as of 2026-12-03).

### Guarantees, TCB and DMA

- **Language and hardware (§§3–4, 6.2, 8).** Applications, libraries and
  kernel cells share one address space (SAS), one privilege level (SPL) and
  one allocator interface, targeting single-operator environments where code
  is written in safe Rust (§§1, 4.1, 8). x86-64 page tables provide page
  permissions and TLB invalidation, and CPU exceptions trigger custom DWARF
  unwinding (even across interrupt/exception frames, §4.2). Two core
  intralingual abstractions subsume OS invariants into Rust types:
  - `MappedPages` (§4.3.1, M.1–M.4): 1:1 bijective virtual-to-physical
    mappings, bounds-checked overlaid borrows (`as_type`, `as_slice`), single
    unmap via `Drop` tied to borrow lifetimes, and (in the paper) distinct
    `MappedPagesMut` and `MappedPagesExec` types.
  - Task lifecycle (`spawn_task<F,A,R>`, §4.3.2, T.1–T.3): `FnOnce` and
    `Send + 'static` bounds end to end, no `fork()`, unwinding on crash, and
    an ownership chain from each task to its entry cell and transitive cell
    dependencies so reachable code/data `MappedPages` outlive the task.
    Restartable tasks require `F: Fn(A) -> R + Clone` and `A: Send + Clone +
    'static` (§6.2).
- **Verification (§8).** None in the paper; an ongoing compiler plugin checks
  whether `unsafe` blocks are "innocuous" (touching only safe-reachable data)
  versus "infectious" (arbitrary pointer dereference), with inline assembly
  whitelisted manually.
- **Trusted and unsafe code.** In 2020 (§1): ~38,000 LoC Rust, 900 LoC
  bootstrap asm, 246 crates (176 first-party), and 72 `unsafe`
  blocks/statements across 21 crates (~4 person-years). In Asterinas's 2025
  Linked Code Size (LCS) audit ([Peng et al. (ATC 2025), Tables 1 and 9][asterinas25]),
  54/171 crates (32%) used `unsafe` and the transitive TCB was **43,978 of
  70,468 LoC (62.4%)**.
- **Drivers, DMA and source observations (`1fbfe56`).** The OSDI 2020 paper
  does not address IOMMU isolation or buggy/malicious DMA; Asterinas (§2.3)
  notes `MappedPages` neither separates core-device MMIO (e.g., Local APIC)
  from peripheral MMIO nor avoids creating Rust `&T` references to externally
  modifiable memory. At commit `1fbfe56`:
  - [mapper.rs][theseus-mapper] adds `zerocopy::FromBytes` to `as_type` /
    `as_slice`, exposes an `unsafe fn map_to_non_exclusive` escape hatch, and
    **omits the paper's `MappedPagesMut`/`MappedPagesExec` types (M.4)**,
    checking `is_writable()` at runtime instead.
  - [crate_swap/src/lib.rs][theseus-swap] has a `FIXME` noting `swap_crates`
    invokes state-transfer functions via `unsafe { ... as_func::<StateTransferFunction>() }`
    without verifying the callee's signature.
  - [kernel/iommu/src/lib.rs][theseus-iommu] (Intel VT-d) documents that
    `init()` "sets up basic structures and prints out information about the
    IOMMU; it doesn't actually create any I/O device page tables", and clears
    `GlobalCommand::TE` under a `TODO` comment saying that line exists only
    to test `set_command_bit`.
  - [kernel/ixgbe/src/lib.rs][theseus-ixgbe] uses `unsafe { Box::from_raw(...) }`
    for queue-register handles ([Peng et al. (ATC 2025), Table 2][asterinas25]).

### State and references required for component replacement

Answering R07's question, Theseus accounts for six categories of state and
references before replacing cells (§§3.1–3.2, 5–6.1):

1. **Runtime-persistent cell bounds and dependencies (§§3.1–3.2, Fig. 1).**
   Each crate compiles to an object file dynamically loaded into disjoint
   `MappedPages` and tracked in a `CellNamespace` with bidirectional
   per-section dependency links; `nano_core` replaces itself at end of boot
   so no base kernel lacks runtime bounds.
2. **Client-owned state via opaque exportation (§5.1).** Per-client progress
   and resource ownership (`MappedPages`, channels, network state) live on
   the client's stack or in `Arc`-shared objects rather than server handle
   tables.
3. **Soft state (§5.2).** Recomputable caches (e.g., clock period) may be
   discarded.
4. **Unavoidable static state in `state_db` (§5.2).** Hardware-required
   tables (GDT, TSS, IDT, page tables) and context for asynchronous hardware
   entry points (interrupts, NIC receive buffers in §7.1) move into
   `state_db`, leaving cells with weak references; `state_db` and the cell
   manager serialize themselves during their own swaps.
5. **Relocations, reachable stacks, `.data`/`.bss` and transfer functions
   (§6.1, Fig. 2).** Cell swapping loads new cells into a fresh
   `CellNamespace`, verifies bidirectional symbols, rewrites relocations and
   dependency edges, updates on-stack references only in tasks whose entry
   cell transitively reaches the old cell, copies `.data`/`.bss`, and runs
   manual transfer functions ([crate_swap][theseus-swap] leaves swapping all
   co-changed crates to the caller).
6. **Deferred unloading via `Arc` chains (§4.3.2 T.3, §6.1).** Old cells
   remain mapped until all tasks and cells drop their `Arc` references.

Documented limits: legacy POSIX file-system semantics and blocked-task
runnability still spill minimal state (§8), and synchronous-only Rust/LLVM
unwind tables cannot release all locals in a hardware-faulted stack frame
(§7.2).

### Evaluation, hardware and baselines

- **Hardware (§§7, 7.3):** Intel NUC 6i7KYK (4 cores / 8 SMT, 2.6 GHz, 32 GB
  RAM); 36-core / 72-SMT Supermicro 119u-7 for runqueue scaling; QEMU + GDB
  for fault injection.
- **Live evolution (§7.1, Fig. 2):** ITC channel swap (19.5 ms total; 385 µs
  median downtime with messages in flight), round-robin to priority scheduler
  + runqueue swap (21.3 ms), and joint Ethernet driver + HTTP update client
  swap (65.6 ms) during checksum-verified downloads.
- **Fault recovery (§7.2, Table 1):** Across 13 deterministic IPC/ITC faults
  (§7.2 text), Theseus recovered 11/13 (2 hung) while MINIX 3 failed 13/13
  (11 kernel crashes, 2 lost messages). In targeted QEMU fault injection
  (800,000 faults directed at task stack, heap and cell memory; 665 = 0.083%
  manifested, Table 1), Theseus recovered **461/665 (69%)** (50 task restarts,
  411 cell reloads) and failed **204/665 (31%)** (94 incomplete unwinding from
  synchronous-only tables, 62 unwinder faults, 30 hung tasks, 18 failed cell
  reloads).
- **Overheads and Linux microbenchmarks (§7.3, Tables 2–3, Figs. 3–4):**
  `MappedPages` beat a red-black VMA tree slightly across $10^2$–$10^5$
  mappings (Fig. 3). Spill-free runqueue removal increased with core count up
  to 72 threads in isolation (Fig. 4a) but was negligible in empty-task spawn
  (Fig. 4b). Safe intralingual slab-heap bookkeeping added up to **22.5%**
  over an unsafe slab (`threadtest` 24.82 vs. 20.27 s; `shbench` 4.89 vs.
  3.99 s, Table 2). On five Rust-ported LMBench microbenchmarks vs. Linux on
  the NUC (Table 3, 100k runs, informative only because Theseus lacks POSIX),
  SAS/SPL lowered null syscall (0.02 vs. 0.28 µs), context switch (0.35 vs.
  0.61 µs), process create (242.11 vs. 567.78 µs), 4 KiB map/write/unmap
  (1.02 vs. 2.04 µs), and 1 B async ITC RTT (1.06 µs vs. 3.65 µs Linux pipe),
  with negligible dynamic-linking overhead. Separately (§7.3 text), Theseus's
  async ITC channel measured 1,664 cycles RTT and a safe shared-atomic
  fastpath measured 687 cycles RTT versus seL4's 401-cycle one-way fastpath
  (no Meltdown mitigations).

## RedLeaf (R08)

RedLeaf is a Rust microkernel using language-enforced **isolation domains**
in ring 0 for zero-copy communication, crash termination and shadow-driver
recovery. [Narayanan et al. (OSDI 2020), §§1, 3][redleaf20]
Repository status: `mars-research/redleaf` (`master`) had its last commit on
2022-05-09 (`7194295`, dormant for ~4 years as of 2026-12-03).

### Guarantees and TCB

- **Language, IDL and runtime (§§1, 3.1, 4.2).** All domains (drivers, Rv6
  POSIX-subset subsystems, user programs) run in ring 0 in one address space
  using five mechanisms: (1) *heap isolation* via per-domain coarse regions
  tracked in a microkernel registry (§3.1.1); (2) *exchangeable types* on a
  shared heap accessed via `RRef<T>` (no raw pointers or private-heap
  references, §3.1.2); (3) *ownership tracking* via single-owned `RRef<T>`
  moves and counted immutable borrows `&RRef<T>`, forbidding mutable
  cross-domain borrows (§§3.1.3, 3.2); (4) *IDL validation* of interfaces
  (§3.1.5) plus a trusted build environment that enforces safe Rust and signs
  a fingerprint of IDL files and compiler flags verified at domain load
  (§4.2); and (5) *generated proxies and continuations* that check liveness,
  save general registers via an assembly trampoline, update `RRef` ownership,
  and unwind threads in a panicked domain to return `RpcResult::Err` (§3.1.4).
- **Verification and hardware (§3).** No formal verification: the authors
  do not address bugs in `unsafe` Rust crates and speculate that all `unsafe`
  code will eventually be verified. No MMU address spaces, privilege rings,
  IOMMU, MPK or EPT are used for isolation; the protection model trusts
  devices (noting IOMMUs could relax this in the future) and excludes side
  channels.
- **Trusted and unsafe code.** The TCB includes the Rust compiler,
  `core`/`alloc`, microkernel, trusted allocator/low-level crates, **trusted
  per-device crates** wrapping registers and DMA rings (§4.3), the IDL
  compiler, and the trusted compilation environment. The paper omits TCB
  line counts; Asterinas's LCS audit ([Peng et al. (ATC 2025), Tables 1 and 9][asterinas25])
  found 36/58 crates (62%) using `unsafe` and a transitive TCB of **17,182 of
  25,992 LoC (66.1%)**. At commit `7194295`, [rref.rs][redleaf-rref] leaves
  `RRef::move_to` safe with `// TODO: move to kernel if possible`, `// TODO:
  mark unsafe`, and `// TODO: race here`, and
  [shadow/bdev/src/lib.rs][redleaf-shadow-bdev] comments out
  `#![forbid(unsafe_code)]`.

### Drivers, DMA, domain reclamation and in-flight recovery

Answering R08's question requires separating RedLeaf's paper design from its
prototype (`7194295`):

- **Memory reclamation after domain crash (§§3.1.1, 3.1.3).** The microkernel
  frees a crashed domain's coarse private regions without destructors, then
  scans the global `RRef` registry and frees root `RRef`s whose `domain_id`
  matches the crashed domain via IDL-registered drop functions; `RRef`s moved
  elsewhere survive. *Source gap (`7194295`):* §3.1.3 states deallocation of
  borrowed `RRef`s is deferred until `borrow_count` reaches zero, but
  `drop_domain()` in [kernel/src/heap.rs][redleaf-heap] checks only
  `*(allocation.domain_id_pointer) == domain_id` and frees immediately
  without reading `borrow_count_pointer`.
- **Transparent recovery with requests in flight (§§3.2, 4.4, 5.4).** In the
  paper design (§4.4), a shadow domain saves initialization capabilities (such
  as `PCI`), catches `RpcResult::Err`, recreates the driver domain and replays
  setup; immutable borrows (`BDev::write(..., &RRef<[u8; BSIZE]>)`) retry
  zero-copy while moved mutable buffers (`BDev::read(..., RRef<...>)`) are
  reallocated by the shadow. *Prototype scope (`7194295`):* recovery (§5.4,
  Fig. 11) was tested **only on the in-memory block device (`membdev`)** via
  `recreate_domain_membdev` ([shadow/bdev][redleaf-shadow-bdev]).
  [shadow/nvme][redleaf-shadow-nvme] and [shadow/net][redleaf-shadow-net]
  move `pci` by value into `create_domain_*`, retain nothing, and act as
  pass-through wrappers with no restart or retry logic.
- **DMA and NVMe completion handling (`7194295`).** Drivers call trusted
  `unsafe` crates (`lib/devices/ixgbe`, `lib/devices/nvme`) that place raw
  `RRef` buffer addresses directly into hardware descriptor/submission rings
  and store in-flight `RRef`s in ring-indexed arrays ([nvme/src/lib.rs][redleaf-nvme],
  [nvme/src/queue.rs][redleaf-nvme-queue], [ixgbe/src/lib.rs][redleaf-ixgbe]).
  - *Completion matching bug in NVMe `RRef` path:* `submit_request_rref`
    stores the buffer at `blkreq_rrefs[cur_idx]` and sets `cid = cur_idx`,
    but `NvmeCompletionQueue::complete()` returns `cq_entry = self.i` (the
    completion-queue head computed by the driver), and `submit_and_poll_rref`
    and `poll_rref` take `blkreq_rrefs[cq_idx]` without reading `entry.cid`
    (the commented-out `assert_eq!(cid, cq_idx)` in `poll_rref` compares
    `cq.get_cq_head()` with itself; `check_io` and `check_io_raw` do index by
    `entry.cid`). Because NVMe allows out-of-order completion
    ([NVMe Base Spec 2.1, §§3.4.1, 4.2][nvme21]), out-of-order completions on
    the `RRef` path return a buffer whose DMA is still active.
  - *Inference from source:* because the prototype has no IOMMU and no device
    reset/quiescence step before `drop_domain()` frees a crashed driver's
    `RRef`s and private descriptor rings, crashing a real DMA driver with
    requests in flight would leave the device able to DMA into freed or
    reallocated memory.

### Evaluation, hardware and baselines

- **Hardware and baselines (§5):** Bare-metal CloudLab, single-core pinned,
  HT/turbo/C-states/DVFS disabled. Network/isolation: two `c220g2` nodes (2×
  Xeon E5-2660 v3 10-core Haswell, 2.6 GHz, 160 GB RAM, Intel X520 10 GbE).
  NVMe: `d430` (2× Xeon E5-2630 8-core Haswell, 2.4 GHz, Intel P3700 400 GB
  PCIe SSD). Baselines: Ubuntu 18.04 / Linux 4.8.4 (speculative mitigations
  off), DPDK, SPDK, seL4 (Meltdown mitigations off), LVDs (VMFUNC/EPT).
- **Boundary crossing latency (§5.1, Table 1, `c220g2`):** seL4 synchronous
  IPC 834 cycles; VMFUNC instruction 169 cycles; LVDs VMFUNC call/reply 396
  cycles; RedLeaf null proxy call **124 cycles** (86 cycles saving registers
  into a continuation); + 1 `RRef<T>` **141 cycles** (+17 cycles); via shadow
  **279 cycles** (Table 1; §5.1 text states 286 cycles), or **297 cycles**
  with 1 `RRef<T>`.
- **I/O batching and recovery (§§5.2, 5.4, Figs. 6–8, 11):**
  - *10 GbE ixgbe (64 B packets):* at batch 1, Linux reached 0.89 Mpps, DPDK
    6.7 Mpps, `redleaf-driver` 6.5 Mpps (paper text says 7% slower, though
    6.7 vs. 6.5 is ~3%), `redleaf-domain` 4.0, `redleaf-shadow` 2.9,
    `rv6-domain` 2.8 and `rv6-shadow` 2.4 Mpps. At batch 32, all RedLeaf
    configs and DPDK saturated 10 GbE line rate (**14.2 Mpps**); software-only
    `nullnet` batch 32 fell from 94 (`redleaf-driver`) to 67 (`rv6-domain`)
    and 55 Mpps (`rv6-shadow`).
  - *NVMe (4 KiB sequential):* read batch 1: Linux `fio` (`libaio` +
    `O_DIRECT`) 13K IOPS, SPDK 452K, `redleaf-driver` 457K; read batch 32:
    Linux 141K, SPDK 454K, RedLeaf 453K; write batch 32: Linux within 3% of
    ~256K peak, RedLeaf 255K. Domain and shadow hops added negligible NVMe
    overhead.
  - *Recovery (`membdev`, 1 crash/s):* read throughput dropped 5% (2,164 to
    2,062 MB/s) and write throughput dropped 16% (423 to 356 MB/s).

## Asterinas (R10)

Asterinas introduces the **framekernel**: a Linux ABI-compatible kernel in
one address space logically split into a small privileged framework (`OSTD`,
the only code allowed to use `unsafe`) and de-privileged safe-Rust OS
services (including drivers, file systems, networking and injected
scheduling/memory policies). [Peng et al. (ATC 2025), §§1, 3–5][asterinas25] ·
[Tian et al. (;login:, June 2025)][asterinas-login]
Repository status: `asterinas/asterinas` (`main`) is actively maintained
(`33c8792`, last commit 2026-12-03).

### Guarantees, verification and TCB

- **Resource classification and ten `OSTD` invariants (§§3–4, Fig. 2).**
  `OSTD` keeps *sensitive* CPU, memory and core-device resources inside the
  framework to prevent language-, environment- and architecture-level UB, and
  exposes *insensitive* abstractions to safe services:
  - *Untyped memory (`UFrame`/`USegment`, §4.2):* externally modifiable pages
    (user-mapped or DMA) are accessed only by copying plain-old-data (`POD`)
    bytes via `VmReader`/`VmWriter`, never Rust `&T` references.
  - *Privilege separation (Inv. 1–7, §§4.2–4.3):* static per-frame metadata
    ensures `Frame::from_unused` uses only unused memory (Inv. 1);
    `UserMode`/`UserContext` filter sensitive `RFLAGS` bits like `IF`/`IOPL`
    (Inv. 2); IOMMU interrupt remapping blocks spoofed traps/IPIs (Inv. 3);
    kernel stack guard pages paired with compile-time frame-size analysis
    protect sensitive kernel memory (Inv. 4); `VmSpace` maps only untyped
    frames into user processes (Inv. 5); IOMMU blocks DMA by default and
    `DmaStream`/`DmaCoherent` map only untyped frames (Inv. 6); `IoMem` /
    `IoPort` allow only ACPI/architecture-approved insensitive ranges (Inv. 7).
  - *Safe policy injection (Inv. 8–10, §4.4, Tables 4–6):* complex policies
    run in safe `Asterinas` while `OSTD` enforces soundness—private
    `is_running` stops an injected `Scheduler` from running one `Task` on two
    CPUs (Inv. 8); `Slab` panics if dropped with active `HeapSlot`s (Inv. 9);
    `HeapSlot::into_box` checks size/alignment (Inv. 10); `OSTD` enforces
    "atomic mode" so IRQ callbacks cannot sleep (§5).
- **Verification and testing.**
  - *`KernMiri` (§6.3, Table 10):* extends Miri (+1,200 LoC) with simulated
    physical memory and paging. Across 134 `ostd::mm` unit tests, it covered
    3,535/3,809 lines (93%) and 145/145 `unsafe` blocks (100%) in 50.50 s vs.
    2.18 s native (~23×; text says ~25×), catching a `Frame::from_unused` vs.
    `Drop` refcount data race and a `HEAP_SPACE` mutability UB (Fig. 9).
    Coverage is bounded by the unit-test suite.
  - *Verus proofs ([CertiK & Tian, 2025-02-13][asterinas-verus]):* in a
    separate repository (`asterinas/vostd`), 11/14 paging targets (`Page`,
    `Cursor` navigation, tree-to-flat refinement) were verified (~6K LoC
    spec, ~2K LoC proof for ~2K LoC executable code), finding a premature
    page-table-node free race. Concurrency verification is listed under future
    plans, `vostd` is not linked into the live kernel binary, and Verus lacks
    some Rust features Asterinas uses (e.g., `DynMetadata`).
  - *Converos ([Tang et al., ATC 2025][converos25]):* applied PlusCal model
    checking to 12 Asterinas concurrency modules (synchronization primitives
    and thread-safety components), uncovering 20 concurrency bugs in four
    person-months.
- **TCB size and fault-isolation scope (§§3, 6.2, Table 9).** **Linked Code
  Size (LCS)** counts source lines that have corresponding statements in LLVM
  IR after LTO across every `unsafe` crate and its transitive dependencies,
  excluding Rust toolchain crates (`core`, `alloc`) per Rule 1. By LCS,
  Asterinas's memory-safety TCB is **10,571 of 75,285 LoC (14.0%)**, vs. Tock
  43.8% (`nrf52840dk`), Theseus 62.4% and RedLeaf 66.1%; over three years
  (>100K LoC repo), `OSTD` grew much more slowly than safe `Asterinas`
  (Fig. 7). `OSTD` bounds **kernel memory safety**, not intra-kernel fault
  isolation: safe services share one kernel heap and address space, and at
  `33c8792` [panic.rs][asterinas-panic] and [oops.rs][asterinas-oops] default
  `PANIC_ON_OOPS` to `true` (halting the kernel on panic; when disabled,
  `catch_panics_as_oops` unwinds only the panicking thread like a Linux oops
  without RedLeaf-style domain reclamation or driver restart).

### Drivers, DMA and source limits (`33c8792`)

The ATC 2025 prototype supports VirtIO Block, VirtIO Network, VirtIO Vsock,
USB controllers and USB HID with DMA buffer pooling (§§5, 6.1.4); desktop
graphics was future work in June 2025 ([;login:][asterinas-login]). At commit
`33c8792`:

1. **Single global IOMMU page table.**
   [ostd/src/arch/x86/iommu/dma_remapping/mod.rs][asterinas-iommu] builds one
   `PageTable<IommuPtConfig>` and assigns shallow copies to all
   `PciDeviceLocation::all()`, enforcing Inv. 6 against sensitive kernel
   memory without isolating one peripheral's DMA buffers from another. (The
   `arm`, `riscv` and `loongarch` IOMMU stubs return `Err(IommuError::NoIommu)`.)
2. **Unimplemented IOTLB flush on unmap.** `unmap_dma_remap()` in
   [ostd/src/mm/dma/util.rs][asterinas-dma-util] calls `iommu::unmap(da)` on
   `DmaStream`/`DmaCoherent` drop, leaves `// FIXME: Flush IOTLBs to prevent
   any future DMA access to the frames`, and defers freeing `da_range`.
   *Inference from source (supported by the `FIXME`):* until IOTLB flushing
   is implemented, an active device with a cached IOTLB entry could write
   into a physical frame after it returns to the frame allocator.

### Evaluation, hardware and baselines

- **Setup (§6.1):** Host with Intel Core i7-10700, 32 GB RAM, Intel
  SSDPEKNW512GB, Ubuntu 22.04 (Linux 6.8.0), QEMU 9.1.0 + KVM. Asterinas and
  baseline **Linux 5.15** (`mitigations=off`, `hugepages=0`) ran inside
  **single-core (`SMP=1`) QEMU/KVM VMs** (`q35`, split IRQ chip,
  `Icelake-Server`, **PCID disabled**, x2APIC, single-queue `virtio-blk`
  depth 64, `virtio-net` tap+vhost). No bare-metal or multi-core results were
  reported (§5).
- **LMbench & macro-benchmarks (§6.1.1–6.1.2, Table 7, Fig. 5, IOMMU on):**
  LMbench geometric mean **1.08×** Linux (`lat_syscall null` 0.066 vs. 0.050
  µs = 0.76×; `lat_ctx 18` 0.829 vs. 0.826 µs = 1.00×; `open`/`stat`
  0.83×/0.75× lacking Linux RCU-walk; `lat_tcp` 1.29–1.95× aided by `smoltcp`
  lacking TCP congestion control, while `bw_tcp` was 0.97–1.27×). Macro
  geomeans: Nginx 1.26.2 **1.17×**, Redis 7.0.15 **1.31×**, SQLite 3.46.1
  **0.85×** (62.44 s vs. 52.88 s Linux, slowed by small `pwrite64` journal
  writes and incomplete block-driver DMA pooling).
- **Safety-check and IOMMU overheads (§§6.1.3–6.1.4, Table 8, Fig. 6):**
  Direct API cycle overhead was **6.7%** for `FrameAlloc::alloc` (12/180
  cycles) and under 3% for all other checks (`Segment` read/write 2.4%/0.8%,
  `IoMem` 1.5%/1.6%, stack guard 0.8%, `Task::yield_now` `is_running` 0.6%,
  `Box::new` 0.7%). With DMA pooling, IOMMU overhead was ≤2.3% on Redis and
  up to 8.3% on SQLite; dynamic map/unmap sharply degraded FIO and `bw_tcp`
  bandwidth (Fig. 6).

## Rust CVEs in Linux

Six Linux CNA CVE records for `rust_binder` (`drivers/android/binder/`,
checked 2026-12-03) provide empirical evidence on both the value and the
limits of moving `unsafe` out of drivers. CVSS scores below are attributed
explicitly to their assigning source (the Linux CNA record or NVD).

- **[`CVE-2025-68260`][cve-2025-68260]** (published 2025-12-16, `node.rs`,
  Linux CNA CVSS 3.1 7.8 High; affected Linux 6.18, fixed in 6.18.1 / 6.19 by
  [3e0ae02][binder-fix]). Framed by the CNA as `"rust_binder: fix race
  condition on death_list"` (not "the first Rust CVE"). An `unsafe`
  intrusive-list removal assumed a `NodeDeath` was either in its owner's
  `death_list` or in no list; safe code in `Node::release` moved all items to
  a stack-local list via `core::mem::take`, dropped the lock and iterated
  unlocked while another thread called `unsafe remove` on the original list,
  corrupting `prev`/`next` pointers and causing a kernel paging fault/oops.
  This exemplifies Asterinas's crate-level TCB rules (§6.2.1, Rules 2–3):
  when a driver crate contains `unsafe`, safe code sharing its invariants can
  cause kernel memory corruption.
- **[`CVE-2025-71181`][cve-2025-71181]** (published 2026-01-31,
  `page_range.rs`; fixed in 6.18.6 / 6.19): recursive spinlock deadlock in
  `rust_shrink_free_page()` after forward-porting to Linux 6.18's per-cgroup
  `list_lru` locking change.
- **[`CVE-2026-23194`][cve-2026-23194]** (published 2026-02-14, `thread.rs`,
  NVD CVSS 3.1 7.8 High, CWE-787; fixed in 6.18.10 / 6.19): the `skip == 0`
  sentinel pattern originated from C Binder, though the record notes
  `binder.c` handles the case correctly—the bug was introduced in Rust
  Binder. An empty FDA at the end of a buffer caused an attempted 8-byte
  out-of-bounds write, which the record states is caught and returns `EINVAL`
  to userspace.
- **[`CVE-2026-43434`][cve-2026-43434]** (published 2026-05-08,
  `page_range.rs`, Linux CNA CVSS 3.1 7.8 High; fixed in 6.18.19 / 6.19.9 /
  7.0): missing VMA ownership check (`vm_ops`/`vm_private_data`) allowed Rust
  Binder to install or zap pages into a replacement VMA at the same address,
  potentially making normally read-only Binder pages writable by the owning
  process.
- **[`CVE-2026-43433`][cve-2026-43433]** (published 2026-05-08, `thread.rs`,
  Linux CNA CVSS 3.1 7.8 High; fixed in 6.18.19 / 6.19.9 / 7.0): TOCTOU
  re-read of the offsets array after copying it into the target process's
  VMA. The record states that if the target process "somehow gains the
  ability to write to its own vma", it could alter an offset before readback,
  with worst-case privilege escalation into the sender, and calls the bug
  "unexploitable without another Binder bug".
- **[`CVE-2026-64467`][cve-2026-64467]** (published 2026-07-25,
  `allocation.rs`, Linux CNA CVSS 3.1 8.8 High; fixed in 6.18.39 / 7.1.4 /
  7.2): walking 8-byte `u64` offsets with a `usize` stride on 32-bit kernels
  over-decremented Binder object reference counts, allowing premature
  `BR_RELEASE` while references still remain (triggering the driver's
  refcount-underflow guard only if an over-decrement would drive a count
  below zero). The Linux CNA's CVSS rationale notes this can create a
  cross-sandbox userspace use-after-free.

Together these records show that keeping `unsafe` out of drivers moves
`CVE-2025-68260`-style memory-corruption invariants into the audited core,
while deadlocks, VMA-ownership mistakes, double-fetch TOCTOU bugs and
reference-accounting errors remain possible in safe Rust services that handle
user-controlled mappings and IPC.

## Limits of language isolation against hostile code

Three later sources bear on running hostile code without hardware walls,
which Singularity did. They were checked on 2026-12-03 for the owner's
[two-path proposal](application.md#option-d-two-application-paths).

- **Speculative execution against language-enforced confidentiality.**
  V8's authors concluded in 2019 that untrusted code can build a universal
  read gadget that reads all memory in the same address space through side
  channels. They found no comprehensive software mitigation on the hardware
  of the time and moved Chrome and V8 to process isolation.
  [Mcilroy et al. (arXiv 2019), abstract][spectre19]
  Swivel later hardened WebAssembly against Spectre attacks that exploit
  the branch, branch-target and return predictors
  ([Narayan et al. (USENIX Security 2021), abstract, §§1, 3][swivel21]).
  Its model assumes "that our Wasm compiler and runtime are correct",
  current microcode and hyperthreading disabled for all but one variant. It
  places memory-subsystem attacks such as Meltdown, MDS and LVI out of scope
  (§3). On the WebAssembly-compatible subset of SPEC CPU2006, its
  deterministic software-only variant was 3.3–86.1% slower than unhardened
  Lucet (geometric mean 47.3%). The variant using Intel CET and MPK was
  8.0–240.2% slower (geometric mean 96.3%), and randomized variants were at
  most 10.3% slower (§1).
- **A compiler bug becomes an isolation bug.** In Wasmtime's Cranelift
  backend for x86-64, folding a shifted WebAssembly address into an x86
  addressing mode produced a 35-bit effective address where WebAssembly
  defines 33 bits. That allowed guest-controlled reads and writes outside
  the sandbox's linear memory. GitHub rated it 9.9 (critical); 4.0.1, 5.0.1
  and 6.0.1 fixed it. [CVE-2023-26489][cve-2023-26489]
- **Safe Rust source is not a boundary against a hostile author.** The
  `cve-rs` crate produces buffer overflows and other memory errors without
  `unsafe` code by exploiting rustc soundness bug
  [#25860][rust-25860]. RustSec lists no patched version.
  [RUSTSEC-2025-0028][rustsec-2025-0028]

*Inference:* language isolation keeps integrity only while the compiler or
an output checker is correct. A single bug there affects every program it
compiled at once. Confidentiality between programs that share an address
space is unestablished for Tembrafo: it depends on the runtime, the CPU's
speculation behaviour and the cost accepted, which R25 must assess.
Singularity planned to
replace trust in its compiler with a small checker of typed assembly
language, and Verve checked every instruction
([Singularity note](singularity.md#trusted-base-and-what-it-leaves-open)).

## Sources

- Kevin Boos, Namitha Liyanage, Ramla Ijaz and Lin Zhong (OSDI 2020, pp.
  1–19). [Theseus: an Experiment in Operating System Structure and State
  Management][theseus20]. Source at `1fbfe56` (2024-09-22):
  [mapper.rs][theseus-mapper], [crate_swap][theseus-swap],
  [iommu][theseus-iommu], [ixgbe][theseus-ixgbe].
- Vikram Narayanan, Tianjiao Huang, David Detweiler, Dan Appel, Zhaofeng Li,
  Gerd Zellweger and Anton Burtsev (OSDI 2020, pp. 21–39). [RedLeaf:
  Isolation and Communication in a Safe Operating System][redleaf20]. Source
  at `7194295` (2022-05-09): [rref.rs][redleaf-rref],
  [heap.rs][redleaf-heap], [shadow/bdev][redleaf-shadow-bdev],
  [shadow/nvme][redleaf-shadow-nvme], [shadow/net][redleaf-shadow-net],
  [nvme/lib.rs][redleaf-nvme], [nvme/queue.rs][redleaf-nvme-queue],
  [ixgbe][redleaf-ixgbe].
- NVM Express, Inc. (2024-08-05). [NVM Express Base Specification, Revision
  2.1][nvme21], §§3.4.1 and 4.2 (Figures 96–98).
- Yuke Peng, Hongliang Tian, Junyang Zhang, Ruihan Li, Chengjun Chen,
  Jianfeng Jiang, Jinyi Xian, Xiaolin Wang, Chenren Xu, Diyu Zhou, Yingwei
  Luo, Shoumeng Yan and Yinqian Zhang (USENIX ATC 2025, pp. 307–323).
  [Asterinas: A Linux ABI-Compatible, Rust-Based Framekernel OS with a Small
  and Sound TCB][asterinas25] · [arXiv:2506.03876][asterinas-arxiv] ·
  [USENIX ;login: overview (2025-06-17)][asterinas-login] ·
  [Verus verification update (2025-02-13)][asterinas-verus] ·
  [Converos (Tang et al., ATC 2025)][converos25]. Source at `33c8792`
  (2026-12-03): [dma/util.rs][asterinas-dma-util],
  [iommu/dma_remapping][asterinas-iommu], [panic.rs][asterinas-panic],
  [oops.rs][asterinas-oops].
- Linux kernel CNA records (checked 2026-12-03):
  [CVE-2025-68260][cve-2025-68260] ([fix commit 3e0ae02][binder-fix]),
  [CVE-2025-71181][cve-2025-71181], [CVE-2026-23194][cve-2026-23194],
  [CVE-2026-43433][cve-2026-43433], [CVE-2026-43434][cve-2026-43434],
  [CVE-2026-64467][cve-2026-64467].
- Ross Mcilroy, Jaroslav Sevcik, Tobias Tebbi, Ben L. Titzer and Toon
  Verwaest (arXiv:1902.05178, 2019, preprint). [Spectre is here to stay: An
  analysis of side-channels and speculative execution][spectre19].
- Shravan Narayan, Craig Disselkoen, Daniel Moghimi, Sunjay Cauligi, Evan
  Johnson, Zhao Gang, Anjo Vahldiek-Oberwagner, Ravi Sahita, Hovav Shacham,
  Dean Tullsen and Deian Stefan (USENIX Security 2021). [Swivel: Hardening
  WebAssembly against Spectre][swivel21].
- Wasmtime/Cranelift advisory GHSA-ff4p-7xrq-q5r8
  ([CVE-2023-26489][cve-2023-26489], checked 2026-12-03).
- RustSec [RUSTSEC-2025-0028][rustsec-2025-0028] (`cve-rs`) and rustc issue
  [#25860][rust-25860], checked 2026-12-03.

[theseus20]: https://files.usenix.org/s3fs-public/cdn/osdi20-boos.pdf
[theseus-mapper]: https://github.com/theseus-os/Theseus/blob/1fbfe567075a65ed749b6680db1aeb538819c70c/kernel/memory/src/paging/mapper.rs
[theseus-swap]: https://github.com/theseus-os/Theseus/blob/1fbfe567075a65ed749b6680db1aeb538819c70c/kernel/crate_swap/src/lib.rs
[theseus-iommu]: https://github.com/theseus-os/Theseus/blob/1fbfe567075a65ed749b6680db1aeb538819c70c/kernel/iommu/src/lib.rs
[theseus-ixgbe]: https://github.com/theseus-os/Theseus/blob/1fbfe567075a65ed749b6680db1aeb538819c70c/kernel/ixgbe/src/lib.rs
[redleaf20]: https://files.usenix.org/s3fs-public/cdn/osdi20-narayanan_vikram.pdf
[redleaf-rref]: https://github.com/mars-research/redleaf/blob/7194295d1968c8013ae6b3d104a9192f03516449/interface/src/rref/rref.rs
[redleaf-heap]: https://github.com/mars-research/redleaf/blob/7194295d1968c8013ae6b3d104a9192f03516449/kernel/src/heap.rs
[redleaf-shadow-bdev]: https://github.com/mars-research/redleaf/blob/7194295d1968c8013ae6b3d104a9192f03516449/domains/usr/shadow/bdev/src/lib.rs
[redleaf-shadow-nvme]: https://github.com/mars-research/redleaf/blob/7194295d1968c8013ae6b3d104a9192f03516449/domains/usr/shadow/nvme/src/lib.rs
[redleaf-shadow-net]: https://github.com/mars-research/redleaf/blob/7194295d1968c8013ae6b3d104a9192f03516449/domains/usr/shadow/net/src/lib.rs
[redleaf-nvme]: https://github.com/mars-research/redleaf/blob/7194295d1968c8013ae6b3d104a9192f03516449/lib/devices/nvme/src/lib.rs
[redleaf-nvme-queue]: https://github.com/mars-research/redleaf/blob/7194295d1968c8013ae6b3d104a9192f03516449/lib/devices/nvme/src/queue.rs
[redleaf-ixgbe]: https://github.com/mars-research/redleaf/blob/7194295d1968c8013ae6b3d104a9192f03516449/lib/devices/ixgbe/src/lib.rs
[nvme21]: https://nvmexpress.org/wp-content/uploads/NVM-Express-Base-Specification-Revision-2.1-2024.08.05-Ratified.pdf
[asterinas25]: https://www.usenix.org/system/files/atc25-peng-yuke.pdf
[asterinas-arxiv]: https://arxiv.org/abs/2506.03876
[asterinas-login]: https://www.usenix.org/publications/loginonline/asterinas-rust-based-framekernel-reimagine-linux-2020s
[asterinas-verus]: https://asterinas.github.io/2025/02/13/towards-practical-formal-verification-for-a-general-purpose-os-in-rust.html
[converos25]: https://www.usenix.org/conference/atc25/presentation/tang
[asterinas-dma-util]: https://github.com/asterinas/asterinas/blob/33c879261f1bbddb35ff4bd601c62be059f4418d/ostd/src/mm/dma/util.rs
[asterinas-iommu]: https://github.com/asterinas/asterinas/blob/33c879261f1bbddb35ff4bd601c62be059f4418d/ostd/src/arch/x86/iommu/dma_remapping/mod.rs
[asterinas-panic]: https://github.com/asterinas/asterinas/blob/33c879261f1bbddb35ff4bd601c62be059f4418d/ostd/src/panic.rs
[asterinas-oops]: https://github.com/asterinas/asterinas/blob/33c879261f1bbddb35ff4bd601c62be059f4418d/kernel/core/src/thread/oops.rs
[cve-2025-68260]: https://www.cve.org/CVERecord?id=CVE-2025-68260
[binder-fix]: https://github.com/torvalds/linux/commit/3e0ae02ba831da2b707905f4e602e43f8507b8cc
[cve-2025-71181]: https://www.cve.org/CVERecord?id=CVE-2025-71181
[cve-2026-23194]: https://www.cve.org/CVERecord?id=CVE-2026-23194
[cve-2026-43433]: https://www.cve.org/CVERecord?id=CVE-2026-43433
[cve-2026-43434]: https://www.cve.org/CVERecord?id=CVE-2026-43434
[cve-2026-64467]: https://www.cve.org/CVERecord?id=CVE-2026-64467
[spectre19]: https://arxiv.org/abs/1902.05178
[cve-2023-26489]: https://github.com/bytecodealliance/wasmtime/security/advisories/GHSA-ff4p-7xrq-q5r8
[rustsec-2025-0028]: https://rustsec.org/advisories/RUSTSEC-2025-0028.html
[rust-25860]: https://github.com/rust-lang/rust/issues/25860
[swivel21]: https://www.usenix.org/conference/usenixsecurity21/presentation/narayan
