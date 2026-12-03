# Isolation foundations

This note records primary-source findings for the Rust isolation systems:
Theseus (R07), RedLeaf (R08) and Asterinas (R10), together with Linux Rust
CVE evidence bearing on R10. R05 (Singularity), R06 (seL4) and R09 (CHERI)
remain to be added. See the [application note](application.md) for Tembrafo
candidates, open questions and the bearing on the
[revocation model](../../experiments/revocation/README.md).

## Comparison of the Rust systems

| Dimension | Theseus (R07, OSDI 2020) | RedLeaf (R08, OSDI 2020) | Asterinas (R10, ATC 2025) |
| --- | --- | --- | --- |
| Execution boundary | Single address space (SAS), single privilege level (SPL); runtime-linked crates ("cells") | SAS, ring 0; compiler- and IDL-enforced domains with private heaps and a shared `RRef` heap | Hardware-isolated user processes (MMU); single-address-space kernel split into `OSTD` (unsafe allowed) and safe services |
| Guarantees from language / runtime | Rust safety + intralingual invariants (`MappedPages` 1:1 mappings, typed task lifecycle, DWARF unwinding, opaque exportation) | Rust safety + heap isolation, exchangeable types, single-owned/read-borrowed `RRef`, IDL-generated proxies and continuations | Rust safety + `OSTD` untyped memory (`UFrame`/`USegment` POD copies), sensitive/insensitive I/O filtering, safe policy injection (Inv. 1–10) |
| Verification | None in paper; ongoing plugin for innocuous vs. infectious `unsafe` | None; leaves verifying `unsafe` crates to future work | `KernMiri` dynamic UB testing on `ostd::mm` (134 tests, 145/145 `unsafe` blocks); separate ongoing Verus proofs in `vostd` |
| Guarantees from hardware | MMU page flags and CPU exceptions; no address-space or ring isolation | None for isolation; relies on x86 traps only for exceptions/interrupts | MMU (user isolation, kernel stack guard pages) and IOMMU (DMA and interrupt remapping) |
| Reported unsafe / TCB size | Paper: ~38K LoC Rust, 900 LoC asm, 72 `unsafe` blocks in 21/246 crates. ATC 2025 LCS audit: 43,978/70,468 LoC (62.4%), 54/171 crates | Paper: not reported. ATC 2025 LCS audit: 17,182/25,992 LoC (66.1%), 36/58 crates | ATC 2025 LCS audit: 10,571/75,285 LoC (14.0%); repo >100K LoC Rust |
| Drivers and DMA | Cells in SAS/SPL; `&T`/`&mut T` over MMIO; later source disables Intel VT-d translation | Safe domains calling trusted `unsafe` device crates (`ixgbe`, `nvme`); trusts devices; no IOMMU; recovery evaluated only on in-memory `membdev` | Safe drivers over `IoMem`/`IoPort` and `DmaStream`/`DmaCoherent`; source (2026-12-03) uses one global IOMMU page table and has an unimplemented IOTLB flush `FIXME` |
| Primary baseline | Rust-ported LMBench vs. Linux (Intel NUC); IPC fault recovery vs. MINIX 3 (QEMU) | Bare-metal CloudLab Haswell vs. Linux 4.8.4, DPDK, SPDK, Nginx, seL4, VMFUNC/LVDs | Single-core QEMU/KVM VM (i7-10700 host) vs. Linux 5.15 (`mitigations=off`, `hugepages=0`, PCID off) |

## Theseus (R07)

Theseus explores OS modularity, live evolution and fault recovery by
minimizing **state spill** (state one component holds on behalf of another)
and using an **intralingual** design that matches the OS execution model to
Rust's runtime model so the compiler can enforce OS semantic invariants.
[Boos et al. (OSDI 2020), §§1, 3–4][theseus20]

### Guarantees: language, verification and hardware

- **Language and compiler.** All code—applications, libraries and kernel
  cells—runs in a single address space (SAS) and single privilege level (SPL)
  with a single global allocator interface, exposing the full system to the
  Rust compiler (§§3, 4.1). Resource invariants are subsumed into Rust types
  across lossless interfaces (§§4.2–4.3):
  - `MappedPages` (§4.3.1, M.1–M.4) enforces 1:1 bijective virtual-to-physical
    mappings (preventing extralingual aliasing beneath the compiler), checked
    bounds on overlaid `&T`/`&[T]` borrows (`as_type`, `as_slice`), single
    unmap via `Drop` tied to borrow lifetimes, and distinct types for mutable
    and executable mappings (`MappedPagesMut`, `MappedPagesExec`).
  - Task lifecycle functions (`spawn_task<F,A,R>`, §4.3.2, T.1–T.3) preserve
    `FnOnce` and `Send + 'static` bounds end to end, exclude `fork()`, clean
    up acquired resources via custom DWARF stack unwinding even through
    interrupt/exception frames (§4.2), and establish an ownership chain from
    each task to its entry cell and transitive cell dependencies so reachable
    code/data `MappedPages` outlive the task (T.3). Restartable tasks further
    require `F: Fn(A) -> R + Clone` and `A: Send + Clone + 'static` (§6.2).
- **Verification.** The paper reports no formal proof of the kernel or its
  `unsafe` blocks. An ongoing compiler plugin checks whether `unsafe` blocks
  are "innocuous" (touching only safe-reachable data) versus "infectious"
  (able to dereference arbitrary pointers), while inline assembly requires
  manual whitelisting (§8).
- **Hardware.** Theseus uses x86-64 page tables for valid/writable/executable
  permissions and TLB invalidation on unmap/remap, and CPU exceptions to
  invoke unwinding and recovery (§§4.3.1, 6.2). It explicitly foregoes
  hardware address spaces and privilege rings between applications and the
  kernel, targeting single-operator environments where applications are
  written in safe Rust (§§1, 4.1, 8).

### Trusted and unsafe code

The trusted base comprises the Rust compiler, `core`/`alloc`, bootstrap
assembly, hardware/firmware and all `unsafe` code plus its dependencies (§8).
In the OSDI 2020 paper (§1), Theseus was ~38,000 LoC of from-scratch Rust,
900 LoC of bootstrap assembly, 246 crates (176 first-party), and 72 `unsafe`
blocks/statements across 21 crates (port I/O, special registers, page-table
walks, context switch and `MappedPages` casts), built in ~4 person-years.

In the later Asterinas audit ([Peng et al. (ATC 2025), Tables 1 and 9][asterinas25]),
54 of 171 crates (32%) contained `unsafe`, and measuring **Linked Code Size
(LCS)**—LTO-linked executable LLVM IR lines across every `unsafe` crate and
its transitive dependencies—put Theseus's memory-safety TCB at 43,978 of
70,468 LoC (62.4%). The gap reflects both codebase growth between 2020 and
2025 and a stricter transitive crate-level TCB definition.

Source inspection of `theseus-os/Theseus` (checked 2026-12-03) shows two
notable details beyond the paper: [mapper.rs][theseus-mapper] adds a
`zerocopy::FromBytes` bound to `as_type`/`as_slice`, but still creates Rust
`&T`/`&mut T` references over MMIO/device memory and exposes an `unsafe fn
map_to_non_exclusive` escape hatch; [crate_swap/src/lib.rs][theseus-swap]
contains a `FIXME` noting that `swap_crates` invokes state-transfer functions
via `unsafe { ... as_func::<StateTransferFunction>() }` without verifying the
callee's signature.

### Drivers and DMA

Drivers run as cells in the same SAS/SPL and map device registers through
`MappedPages` (§4.3.1 Listing 1; §7.1). The OSDI 2020 paper does not address
IOMMU isolation or buggy/malicious DMA. Inspecting `theseus-os/Theseus` on
2026-12-03 confirms:

- [kernel/iommu/src/lib.rs][theseus-iommu] (Intel VT-d) explicitly documents
  that it only parses basic structures and prints capability info ("doesn't
  actually create any I/O device page tables") and disables translation
  (`set_command_bit(GlobalCommand::TE, false, ...)`).
- [kernel/ixgbe/src/lib.rs][theseus-ixgbe] uses `unsafe { Box::from_raw(...) }`
  to construct queue-register handles (also noted in
  [Peng et al. (ATC 2025), Table 2][asterinas25]).
- Asterinas's critique (§2.3) notes that `MappedPages` neither separates
  sensitive core-device MMIO (such as the Local APIC) from peripheral MMIO nor
  avoids handing out Rust `&T`/`&mut T` references to externally modifiable
  memory.

### State and references required for component replacement

Answering R07's backlog and security-note question, Theseus accounts for six
categories of state and references before replacing cells (§§3.1–3.2, 5–6.1):

1. **Runtime-persistent cell bounds and dependency graph (§3.1, Fig. 1).**
   Every crate compiles to an object file dynamically loaded into
   non-overlapping `MappedPages`, tracked in a `CellNamespace` with
   bidirectional per-section incoming/outgoing dependency links. Even the
   bootstrap `nano_core` replaces itself with dynamically loaded cells at the
   end of boot so no "base kernel" lacks runtime bounds (§3.2).
2. **Client-owned state via opaque exportation (§5.1).** Per-client progress
   and resource ownership (`MappedPages`, channel endpoints, network state)
   live on the client's stack or in `Arc`-shared heap objects rather than in
   server handle tables, reducing server state and increasing quiescence.
3. **Soft state (§5.2).** Recomputable caches (e.g., clock period) may be
   discarded without error.
4. **Unavoidable static state in `state_db` (§5.2).** Hardware-required
   "clientless" tables (GDT, TSS, IDT, page tables) and context for
   asynchronous hardware entry points (interrupt handlers, NIC asynchronous
   receive buffers in §7.1) cannot be exported to clients. Singleton cells
   move them into `state_db` and hold weak references; `state_db` and the
   cell manager themselves cooperate in their own swaps by serializing state.
5. **Relocations, reachable stacks, `.data`/`.bss` and transfer functions
   (§6.1, Fig. 2).** Cell swapping loads new cells into a fresh
   `CellNamespace`, verifies bidirectional symbol compatibility, rewrites
   relocations and dependency edges in dependent cells, updates on-stack
   references only in tasks whose entry cell transitively reaches the old
   cell, copies `.data`/`.bss`, and runs manual state-transfer functions
   (automated generation remained ongoing work; in
   [crate_swap/src/lib.rs][theseus-swap] callers remain responsible for
   swapping all affected crates when types or signatures change).
6. **Deferred unloading via `Arc` chains (§4.3.2 T.3, §6.1).** Removing old
   cells from `CellNamespace` does not unmap them until all tasks and cells
   drop their `Arc` references.

Two limits remain documented in the paper: legacy POSIX file-system semantics
and blocked-task runnability still spill minimal state (§8), and Rust/LLVM's
synchronous-only unwinding tables leave hardware faults between panic sites
unable to release all local variables in the faulted frame (§7.2).

### Evaluation, hardware and baselines

- **Hardware (§§7, 7.3):** Intel NUC 6i7KYK (4 cores / 8 SMT, 2.6 GHz, 32 GB
  RAM) for evolution and microbenchmarks; 36-core / 72-SMT Supermicro 119u-7
  for runqueue-removal scaling; QEMU with GDB for fault injection.
- **Live evolution (§7.1, Fig. 2):** Three case studies: synchronous-to-async
  ITC channel swap (19.5 ms total; 385 µs median critical downtime with
  messages in flight), round-robin to priority scheduler + runqueue swap
  (21.3 ms total), and joint Ethernet driver + HTTP update client
  meta-evolution (65.6 ms total) while downloading checksum-verified files.
- **Fault recovery (§7.2, Table 1):** Across 13 deterministic IPC/ITC faults
  compared with MINIX 3, Theseus recovered 11/13 (2 hung) while MINIX 3
  failed 13/13 (11 kernel crashes, 2 lost messages). In QEMU hardware fault
  injection (800,000 faults injected; 665 = 0.083% manifested), Theseus
  recovered **461/665 (69%)** (50 task restarts, 411 cell reloads) and failed
  **204/665 (31%)** (94 incomplete unwinding from synchronous-only unwind
  tables, 62 unwinder faults, 30 hung tasks, 18 failed cell reloads).
- **Cost of intralinguality (§7.3, Tables 2–3, Figs. 3–4):** `MappedPages`
  was constant-time and slightly faster than a red-black VMA tree across
  $10^2$–$10^5$ mappings (Fig. 3). Spill-free runqueue removal scaled
  linearly with core count up to 72 hardware threads in isolation (Fig. 4a)
  but was negligible inside empty-task spawn (Fig. 4b). Safe intralingual
  slab-heap bookkeeping added up to **22.5%** overhead over an unsafe slab
  (`threadtest` 100M 8 B allocs: 24.82 s vs. 20.27 s; `shbench` 20M
  1–1000 B allocs: 4.89 s vs. 3.99 s, Table 2). On five Rust-ported LMBench
  microbenchmarks vs. Linux (Table 3, 100k iterations, NUC), SAS/SPL avoided
  ring/address-space crossings (null syscall 0.02 vs. 0.28 µs; context switch
  0.35 vs. 0.61 µs; create process 242.11 vs. 567.78 µs; 4 KiB map/write/unmap
  1.02 vs. 2.04 µs; 1 B async ITC RTT 1.06 µs / 1,664 cycles vs. 3.65 µs
  Linux pipe), with negligible difference between dynamically and statically
  linked Theseus; a safe shared-atomic ITC fastpath reached 687 cycles RTT
  vs. seL4's 401-cycle one-way fastpath (no Meltdown mitigations). The
  authors explicitly note Theseus lacks POSIX and macrobenchmarks, so the
  Linux numbers are informative rather than conclusive (§§1, 7.3).

## RedLeaf (R08)

RedLeaf is a Rust microkernel that replaces hardware address spaces with
lightweight, language-enforced **isolation domains** supporting zero-copy
communication, clean crash termination and shadow-driver restart.
[Narayanan et al. (OSDI 2020), §§1, 3][redleaf20]

### Guarantees: language, verification and hardware

- **Language, IDL and runtime.** The microkernel and all domains—device
  drivers, the Rv6 POSIX-subset subsystems and user programs—run in ring 0 in
  one address space (§3). Fault isolation relies on five mechanisms (§§1, 3.1):
  1. *Heap isolation (§3.1.1):* Each domain gets coarse-grained untyped
     regions from the microkernel (tracked in a heap registry) managed
     internally by a trusted allocator crate. No domain may hold pointers
     into another domain's private heap, stack or globals.
  2. *Exchangeable types (§3.1.2):* Cross-domain data lives on a global
     shared heap accessed via `RRef<T>`, restricted to `RRef<T>`, primitive
     `Copy` types (no arbitrary references or raw pointers), composites of
     exchangeable types, and trait references whose methods take exchangeable
     types and return `RpcResult<T>`.
  3. *Ownership tracking (§3.1.3, §3.2):* `RRef<T>` uses single ownership
     (move semantics) for mutable transfer and counted immutable borrows
     (`&RRef<T>`) for read-only sharing. Mutable cross-domain borrows are
     forbidden so a crashing callee cannot leave a partially mutated object
     in its caller. Only the root of an `RRef` tree carries a valid
     `domain_id`; generated field accessors assign a `domain_id` when a child
     `RRef` is extracted.
  4. *Static IDL validation and trusted compilation (§§3.1.5, 4.2):* The
     RedLeaf IDL compiler validates exchangeability and generates entry
     points and proxies. A trusted build environment enforces safe Rust and
     whitelisted crates and signs a fingerprint of IDL definitions and
     compiler flags that the microkernel checks on domain load.
  5. *Cross-domain call proxies and continuations (§3.1.4):* Generated
     proxies check callee liveness, record the migrating thread's domain
     transition in the microkernel, save all general registers via an
     assembly trampoline onto a per-thread continuation stack, update `RRef`
     ownership/borrow counts, and wrap trait arguments. On panic, threads
     inside the crashed domain unwind to the domain entry continuation and
     return an `RpcResult` error to the caller.
- **Verification.** None. The authors do not address bugs in `unsafe` Rust
  crates and leave verifying them to future work (§3 Protection model).
- **Hardware.** No MMU address spaces, privilege rings, IOMMU, MPK or EPT are
  used for isolation; side channels and malicious devices are outside the
  protection model (§§3, 5.1).

### Trusted and unsafe code

RedLeaf's TCB (§3) includes the Rust compiler, `core`/`alloc`, the
microkernel, trusted low-level/allocator crates, **trusted per-device
crates** wrapping device registers and DMA rings (§4.3), the IDL compiler,
and the trusted compilation environment.

The OSDI 2020 paper does not report TCB line counts. Asterinas's later
source audit ([Peng et al. (ATC 2025), Tables 1 and 9][asterinas25]) found
**36 of 58 crates (62%)** using `unsafe` and a transitive Linked Code Size
TCB of **17,182 of 25,992 LoC (66.1%)**, driven largely by safe domains
depending on self-maintained `unsafe` library and device crates.

Source inspection of `mars-research/redleaf` (checked 2026-12-03) also finds
implementation gaps relative to the paper: [rref.rs][redleaf-rref] leaves
`RRef::move_to` safe with `// TODO: move to kernel if possible`, `// TODO:
mark unsafe`, and `// TODO: race here`; [shadow/bdev/src/lib.rs][redleaf-shadow-bdev]
comments out `#![forbid(unsafe_code)]` to call `unsafe` domain-restart helpers.

### Drivers, DMA, domain reclamation and in-flight recovery

Answering R08's backlog and security-note questions requires separating what
RedLeaf's paper design specifies from what its prototype actually tested and
implemented:

- **Memory reclamation after a domain fails (§§3.1.1, 3.1.3).** Because
  private heaps are unreferenced externally, the microkernel walks the
  crashed domain's region registry and frees all coarse-grained private
  regions without running destructors. On the shared heap, the microkernel
  scans the global `RRef` registry and frees all root `RRef`s whose
  `domain_id` matches the crashed domain using IDL-registered type-specific
  cleanup functions; objects moved to other domains before the crash survive.
  *Source caveat (checked 2026-12-03):* although §3.1.3 states that
  deallocation of a crashed domain's `RRef` is deferred until `borrow_count`
  reaches zero, `drop_domain()` in [kernel/src/heap.rs][redleaf-heap] checks
  only `*(allocation.domain_id_pointer) == domain_id` and immediately drops
  and frees the allocation without consulting `borrow_count_pointer`.
- **Transparent recovery with requests in flight (§§3.2, 4.4, 5.4).** An
  unprivileged shadow domain wraps the driver trait, retains initialization
  capabilities (such as `PCI`) and replays driver setup after catching an
  `RpcResult::Err` from a crashed driver proxy:
  - For **immutable borrows** (`BDev::write(&self, block, data: &RRef<[u8;
    BSIZE]>)`, Fig. 3), Rust guarantees the driver could not mutate `data`,
    so the shadow retries with the same `RRef` without copying.
  - For **moved mutable buffers** (`BDev::read(..., data: RRef<[u8; BSIZE]>)`),
    ownership moved to the driver before the crash and is reaped with it; in
    [shadow/bdev/src/lib.rs][redleaf-shadow-bdev], the shadow allocates a new
    `RRef::new([0u8; BSIZE])` and retries the read.
- **Drivers and DMA limits (paper §3, §4.3, §5.4 and source checked
  2026-12-03).** Drivers run as safe domains calling trusted `unsafe` device
  crates (`lib/devices/ixgbe`, `lib/devices/nvme`), receiving typed `BARAddr`
  capabilities from the `pci` domain. **Devices are trusted and there is no
  IOMMU.** Crucially, RedLeaf's driver-recovery experiment (§5.4, Fig. 11)
  injected crashes **only into an in-memory block device (`membdev`)**, not
  into NVMe or ixgbe. Inspecting `mars-research/redleaf` confirms:
  1. [shadow/nvme/src/lib.rs][redleaf-shadow-nvme] and
     [shadow/net/src/lib.rs][redleaf-shadow-net] contain pass-through
     wrappers with **no restart or retry logic**; they measure only the
     overhead of a shadow hop.
  2. [lib/devices/nvme/src/lib.rs][redleaf-nvme] (`submit_and_poll_rref`)
     and [lib/devices/ixgbe/src/lib.rs][redleaf-ixgbe]
     (`tx_submit_and_poll_rref`, `rx_submit_and_poll_rref`) pass raw `RRef`
     buffer addresses directly into hardware submission/descriptor rings and
     store the in-flight `RRef`s in ring-indexed driver arrays
     (`blkreq_rrefs`, `transmit_rrefs`, `receive_rrefs`).
  3. Because there is no IOMMU and no device reset/quiescence step before
     `drop_domain()` frees a crashed driver's `RRef`s and private descriptor
     rings, crashing a real DMA driver with hardware requests in flight
     leaves the device able to DMA into freed or reallocated memory.

### Evaluation, hardware and baselines

- **Hardware and baseline (§5):** Bare-metal CloudLab. Network/isolation:
  two `c220g2` servers (2× Intel Xeon E5-2660 v3 10-core Haswell, 2.6 GHz,
  160 GB RAM, dual-port Intel X520 10 GbE). NVMe: `d430` node (2× Intel
  Xeon E5-2630 8-core Haswell, 2.4 GHz, PCIe 400 GB Intel P3700 SSD). HT,
  turbo boost, C-states and frequency scaling disabled; single-core pinned
  runs. Baselines: Ubuntu 18.04 / Linux 4.8.4 (speculative-execution
  mitigations off), DPDK, SPDK, Nginx (`wrk`), seL4 (Meltdown mitigations
  off), LVDs (VMFUNC/EPT).
- **Domain crossing latency (§5.1, Table 1, `c220g2`):** seL4 synchronous
  IPC 834 cycles; VMFUNC instruction 169 cycles; LVDs VMFUNC call/reply 396
  cycles; RedLeaf null proxy call **124 cycles** (86 cycles to save registers
  into a continuation); + 1 `RRef<T>` **141 cycles** (+17 cycles); via shadow
  **279 cycles** (Table 1; §5.1 text states 286 cycles), or **297 cycles**
  with 1 `RRef<T>`.
- **Rust vs. C (§5.1, Fig. 5):** On an open-addressed FNV hash table
  ($2^{12}$–$2^{26}$ entries, 75% full), idiomatic Rust using `Option<T>` was
  ~25% slower than C due to layout overhead; C-style Rust matched or beat C
  by 3–10 cycles (47 vs. 50 instructions).
- **10 GbE ixgbe (64 B packets, 1 core, §5.2.1, Figs. 6–7):** At batch 1,
  Linux reached 0.89 Mpps, DPDK 6.7 Mpps, `redleaf-driver` 6.5 Mpps (-7% vs.
  DPDK), `redleaf-domain` 4.0 Mpps, `redleaf-shadow` 2.9 Mpps, `rv6-domain`
  2.8 Mpps and `rv6-shadow` 2.4 Mpps. At batch 32, all RedLeaf
  configurations and DPDK saturated 10 GbE line rate (**14.2 Mpps**). On a
  software-only `nullnet` driver, batch 1 fell from 29.5 Mpps
  (`redleaf-driver`) to 5.3 (`rv6-domain`) and 3.6 Mpps (`rv6-shadow`), and
  batch 32 fell from 94 to 67 and 55 Mpps.
- **NVMe (4 KiB sequential, 1 core, §5.2.2, Fig. 8):** Read batch 1: Linux
  `fio` (`libaio` + `O_DIRECT`) 13K IOPS, SPDK 452K IOPS, `redleaf-driver`
  457K IOPS. Read batch 32: Linux 141K, SPDK 454K, RedLeaf 453K IOPS. Write
  batch 32: Linux within 3% of ~256K peak, RedLeaf 255K IOPS. Domain and
  shadow crossings added negligible overhead on NVMe.
- **Applications (1 core, §5.3, Figs. 9–10):** Maglev (batch 32, 1M flows):
  Linux 1 Mpps, C-DPDK 9.7 Mpps, `redleaf-driver` 7.2 Mpps, `rv6-domain` 5.3
  Mpps, `rv6-shadow` 5.1 Mpps. Key-value store (1M/16M entries): safe
  `redleaf-driver` achieved 61–86% of C-DPDK due to `Vec::extend_from_slice`
  checks/copies (an experimental unsafe-typecast variant disallowed in safe
  domains reached 85–94%). Static `httpd` (`wrk`, 1 thread, 20 connections):
  Nginx/Linux 70.9K req/s, `redleaf-driver` 212K, `rv6-domain` 181.4K,
  `rv6-shadow` 178.9K req/s.
- **Recovery (§5.4, Fig. 11):** Rv6 file system over in-memory `membdev`
  with an injected driver crash every 1 s: read throughput dropped 5%
  (2,164 to 2,062 MB/s) and write throughput dropped 16% (423 to 356 MB/s).

## Asterinas (R10)

Asterinas introduces the **framekernel** architecture: a Linux ABI-compatible
kernel running in one address space, logically split into a small privileged
OS framework (`OSTD`, the only code permitted to use `unsafe`) and
de-privileged OS services (`Asterinas`, written entirely in safe Rust,
including drivers, file systems, networking and injected scheduling/memory
policies). [Peng et al. (ATC 2025), §§1, 3–5][asterinas25] ·
[Tian et al. (;login:, June 2025)][asterinas-login]

### Guarantees: language, verification and hardware

- **Resource classification and ten `OSTD` invariants (§§3–4, Fig. 2).**
  `OSTD` classifies CPU, memory and devices into *sensitive* resources (kept
  inside `OSTD` to prevent language-, environment- and architecture-level UB)
  and *insensitive* resources exposed to safe services:
  - **Untyped memory (`UFrame` / `USegment`, §4.2):** User-mapped and
    DMA-capable frames cannot uphold Rust reference aliasing or type
    invariants because user code or devices can mutate them externally.
    `OSTD` therefore exposes them only through copy-based plain-old-data
    (`POD`) read/write APIs (`VmReader`/`VmWriter`), never `&T`/`&mut T`.
  - **Frame ownership (Inv. 1, §§4.2, 4.4.2):** A static per-frame metadata
    and refcount array ensures `Frame::from_unused` constructs a `Frame` or
    `Segment` only from unused physical memory, allowing the buddy frame
    allocator (`FrameAlloc`) to be safely injected outside `OSTD`.
  - **CPU and memory privilege separation (Inv. 2–7, §4.3):**
    - *Inv. 2:* `UserMode`/`UserContext` expose only user-mode CPU state and
      filter sensitive `RFLAGS` bits (`IF`, `IOPL`).
    - *Inv. 3 (hardware IOMMU):* Interrupt remapping stops peripheral devices
      from spoofing exceptions, traps or IPIs.
    - *Inv. 4 (hardware MMU + compile check):* Sensitive kernel memory stays
      in `OSTD`; every `Task` stack has a guard page paired with compile-time
      stack-frame size analysis so no single frame can jump past the guard.
    - *Inv. 5 (hardware MMU):* `VmSpace` maps only `UFrame`/`USegment` into
      user processes.
    - *Inv. 6 (hardware IOMMU):* Physical memory is DMA-inaccessible by
      default; `DmaStream`/`DmaCoherent` map only `UFrame`/`USegment`.
    - *Inv. 7:* `IoMem`/`IoPort` may be instantiated only for ranges labeled
      insensitive via architecture definitions, ACPI tables and core drivers.
  - **Safe policy injection (Inv. 8–10, §4.4, Tables 4–6):** Complex policies
    stay in safe `Asterinas` while `OSTD` checks soundness at the boundary:
    *Inv. 8* prevents an injected `Scheduler`/`RunQueue` from running one
    `Task` on two CPUs via a private `is_running` flag; *Inv. 9* panics if an
    injected `Slab` is dropped while any `HeapSlot` remains active; *Inv. 10*
    checks size and alignment in `HeapSlot::into_box`. `OSTD` also enforces
    "atomic mode" so safe IRQ callbacks cannot sleep (§5).
- **Verification and UB testing.**
  - **`KernMiri` (§6.3, Fig. 8, Table 10):** Extends Miri (+1,200 LoC) with
    simulated physical memory, basic paging and page-state shims. Across 134
    unit tests in `ostd::mm` (`dma`, `frame`, `heap`, `kspace`, `page_table`,
    `io`, `vm_space`), `KernMiri` covered **3,535/3,809 lines (93%)** and
    **145/145 `unsafe` blocks (100%)** in 50.50 s vs. 2.18 s native (~23×;
    text summarizes ~25×), detecting real UBs including a `Frame::from_unused`
    vs. `Drop` refcount data race and a `HEAP_SPACE` immutable-to-mutable
    pointer UB (§6.3.2, Fig. 9). As dynamic test interpretation, coverage is
    bounded by the unit-test suite.
  - **Verus formal verification (separate ongoing effort,
    [CertiK & Tian, 2025-02-13][asterinas-verus]):** In a separate repository
    (`asterinas/vostd`), 11 of 14 paging targets (`Page` refcounting,
    `Cursor` navigation, tree-to-flat refinement) were verified with ~6K LoC
    of spec and ~2K LoC of proof for ~2K LoC of executable code, finding a
    premature page-table-node free race. The authors note concurrency proofs
    remain ongoing, `vostd` is not yet linked into the live kernel binary,
    and Verus lacks some Rust features Asterinas uses (e.g., `DynMetadata`).
  - Companion ATC 2025 work (`Converos`) applies model checking to
    concurrency bugs in safe Asterinas services ([;login:][asterinas-login]).

### Trusted and unsafe code

The memory-safety TCB (§§3, 6.2.1) consists of `OSTD` and its crate
dependencies, plus the Rust toolchain/`core`/`alloc`, bootloader, firmware,
CPU and core devices (APIC, IOMMU). Safe OS services, user processes and
peripheral devices sit outside the *memory-safety* TCB.

In the ATC 2025 Linked Code Size audit (Table 9, counting every `unsafe`
crate plus all crates it depends on via LTO-linked executable LLVM IR lines),
**Asterinas's TCB is 10,571 of 75,285 LoC (14.0%)**, compared with Tock
2,903/6,628 (43.8%, `nrf52840dk`), Theseus 43,978/70,468 (62.4%) and RedLeaf
17,182/25,992 (66.1%). Across three years of repository growth (>100K LoC
Rust, >50 contributors), non-TCB `Asterinas` grew steeply while `OSTD` grew
slowly (§§5, 6.2.2, Fig. 7).

Crucially, `OSTD` bounds **kernel memory safety (absence of UB)**, not
intra-kernel fault isolation or authority separation among safe services:

- All safe services share one kernel address space and heap. Dropping a
  `Slab` with active slots panics (§4.4.3). Source inspection on 2026-12-03
  of [ostd/src/panic.rs][asterinas-panic] and
  [kernel/core/src/thread/oops.rs][asterinas-oops] shows `PANIC_ON_OOPS`
  defaults to `true` (halting the kernel on panic); even when disabled,
  `catch_panics_as_oops` only unwinds the single panicking thread like a
  Linux oops without RedLeaf-style domain heap reclamation or driver restart.

### Drivers and DMA

Peripheral devices are untrusted for kernel memory safety (§3) and accessed
through `IoMem`/`IoPort`, `IrqLine` and `DmaStream`/`DmaCoherent` over
`UFrame`/`USegment`. The ATC 2025 prototype supports VirtIO Block, VirtIO
Network, VirtIO Vsock, USB controllers and USB HID, using DMA buffer pooling
to avoid frequent IOTLB invalidations (§§5, 6.1.4); desktop graphics was
future work as of June 2025 ([;login:][asterinas-login]).

Source inspection of `asterinas/asterinas` on 2026-12-03 reveals two
important DMA implementation limits not visible from the paper's invariants:

1. **Single global IOMMU page table across all PCI devices.**
   [ostd/src/arch/x86/iommu/dma_remapping/mod.rs][asterinas-iommu] creates
   one `PageTable<IommuPtConfig>` and assigns shallow copies of it to every
   `PciDeviceLocation::all()`. That enforces Inv. 6 (no device can DMA into
   sensitive kernel memory) but does **not** isolate one peripheral's DMA
   buffers from another peripheral. (The `arm`, `riscv` and `loongarch` IOMMU
   modules currently return `Err(IommuError::NoIommu)`.)
2. **Unimplemented IOTLB flush on DMA unmap.**
   `unmap_dma_remap()` in [ostd/src/mm/dma/util.rs][asterinas-dma-util] calls
   `iommu::unmap(da)` when `DmaStream` or `DmaCoherent` is dropped, but
   leaves `// FIXME: Flush IOTLBs to prevent any future DMA access to the
   frames` and defers freeing `da_range` until IOTLB flushes are supported.
   Without an IOTLB flush before the dropped `USegment`'s physical frames
   return to the frame allocator, an active device with a cached IOTLB entry
   could write into a recycled frame.

### Evaluation, hardware and baselines

- **Hardware and setup (§6.1):** Host with Intel Core i7-10700, 32 GB RAM,
  Intel SSDPEKNW512GB SSD, Ubuntu 22.04 (Linux 6.8.0) and QEMU 9.1.0 + KVM.
  Both Asterinas and baseline **Linux 5.15** (`mitigations=off`,
  `hugepages=0`) ran inside **single-core (`SMP=1`) QEMU/KVM VMs** (`q35`,
  split IRQ chip, `Icelake-Server`, **PCID disabled**, x2APIC, `virtio-blk`
  single queue depth 64, `virtio-net` tap+vhost). Neither bare-metal nor
  multi-core SMP results were reported (§5).
- **LMbench microbenchmarks (§6.1.1, Table 7, IOMMU on, 10-run average):**
  Geometric mean normalized score **1.08×** Linux (`lat_syscall null` 0.066
  vs. 0.050 µs = 0.76×; `lat_ctx 18` 0.829 vs. 0.826 µs = 1.00×; `lat_proc
  fork` 57.46 vs. 59.20 µs = 1.03×; `lat_pagefault` 0.100 vs. 0.109 µs =
  1.09×; `open`/`stat` 0.83×/0.75× because Asterinas lacks Linux RCU-walk;
  loopback/VirtIO TCP 1.29–1.95× partly because `smoltcp` lacks TCP
  congestion control).
- **Macro-benchmarks (§6.1.2, Fig. 5, Tables 11–12):**
  - *Nginx 1.26.2* (`ab -c 32 -n 200000`, 4–64 KiB): geomean **1.17×** Linux
    (22,912 vs. 19,227 rps at 4 KiB aided by `smoltcp` lacking congestion
    control; drops to 9,234 rps at 64 KiB due to an extra copy in `sendfile`).
  - *Redis 7.0.15* (`redis-benchmark`): geomean **1.31×** Linux (`GET`
    218,670 vs. 155,994 rps).
  - *SQLite 3.46.1* (`speedtest1 --size 1000`, Ext2 on `virtio-blk`): geomean
    **0.85×** Linux (total 62.44 s with IOMMU / 62.07 s without IOMMU vs.
    52.88 s Linux; worst case Test 200 VACUUM at 72% with IOMMU / 77% without,
    driven by frequent 4-byte `pwrite64` journal writes and incomplete
    block-driver DMA pooling).
- **Safety-check and IOMMU micro-overheads (§§6.1.3–6.1.4, Table 8, Fig. 6):**
  Direct API cycle checks showed `FrameAlloc::alloc` ownership checking at
  12/180 cycles (**6.7%**) and all other checks under 3% (`Segment` read/write
  2.4%/0.8%, `IoMem` read/write 1.5%/1.6%, `KernelStack::new` guard page
  0.8%, `Task::yield_now` `is_running` check 0.6%, `Box::new` 0.7%). With
  DMA pooling, IOMMU overhead was at most 2.3% on Redis (`SPOP`) and up to
  8.3% on SQLite; switching to dynamic map/unmap sharply degraded FIO and
  `bw_tcp` bandwidth (Fig. 6).

## Rust CVEs in Linux

Linux CNA CVE records for `rust_binder` (`drivers/android/binder/`, verified
2026-12-03) provide empirical evidence on both the value and the boundary of
Asterinas's framekernel model:

- **`CVE-2025-68260` (memory corruption via `unsafe` invariant violation).**
  Published 2025-12-16 (CVSS 3.1 7.8 High, affecting Linux 6.18, fixed in
  6.18.1 and 6.19 by commit [3e0ae02][binder-fix]). The Linux CNA record
  frames it as `"rust_binder: fix race condition on death_list"` (it does not
  call it "the first Rust CVE"). In `drivers/android/binder/node.rs`, an
  `unsafe` intrusive-list removal (`unsafe { node_inner.death_list.remove(self) }`)
  assumed a `NodeDeath` was either in its owner's `death_list` or in no list;
  safe code in `Node::release` used `core::mem::take` to move all items to a
  stack-local list, dropped the lock and iterated unlocked while another
  thread called `unsafe remove` on the original list, corrupting `prev`/`next`
  pointers and causing a kernel paging fault/oops. [CVE-2025-68260][cve-2025-68260]
  This directly illustrates Asterinas's crate-level TCB rules (§6.2.1, Rules
  2–3): when a driver crate contains `unsafe`, nearby safe code sharing its
  invariants can silently violate memory safety.
- **Follow-on 2025–2026 `rust_binder` CVEs (limits beyond memory safety).**
  Four later Linux CNA records in the same driver show what safe Rust catches
  and what it does not:
  - [`CVE-2026-23194`][cve-2026-23194] (published 2026-02-14, `thread.rs`): an
    out-of-bounds offset bug ported from C Binder's `skip == 0` sentinel was
    caught at runtime and returned `EINVAL` instead of corrupting memory.
  - [`CVE-2025-71181`][cve-2025-71181] (published 2026-01-31, `page_range.rs`):
    recursive spinlock deadlock after forward-porting to Linux 6.18's
    per-cgroup `list_lru` locking change.
  - [`CVE-2026-43434`][cve-2026-43434] (`page_range.rs`, CVSS 7.8 High) and
    [`CVE-2026-43433`][cve-2026-43433] (`thread.rs`, CVSS 7.8 High), both
    published 2026-05-08 (fixed in 6.18.19, 6.19.9, 7.0): missing VMA
    ownership validation plus a TOCTOU re-read of transaction offsets from a
    receiver-writable VMA enabled local privilege/capability escalation into
    the sender without Rust memory-safety UB.
  - [`CVE-2026-64467`][cve-2026-64467] (published 2026-07-25, `allocation.rs`,
    CVSS 8.8 High): using `usize` instead of `u64` for the offsets-array
    stride on 32-bit kernels over-decremented Binder object refcounts,
    triggering premature `BR_RELEASE` (cross-sandbox userspace UAF) until
    caught by a refcount-underflow guard.

Together these records support Asterinas's claim that keeping `unsafe` out of
drivers prevents `CVE-2025-68260`-style kernel memory corruption, while
confirming that safe Rust alone does not prevent deadlocks, VMA/authority
confusion or protocol logic bugs inside a shared kernel privilege domain.

## Sources

- Kevin Boos, Namitha Liyanage, Ramla Ijaz and Lin Zhong (OSDI 2020, pp.
  1–19). [Theseus: an Experiment in Operating System Structure and State
  Management][theseus20]. Source checked 2026-12-03:
  [mapper.rs][theseus-mapper], [crate_swap][theseus-swap],
  [iommu][theseus-iommu], [ixgbe][theseus-ixgbe].
- Vikram Narayanan, Tianjiao Huang, David Detweiler, Dan Appel, Zhaofeng Li,
  Gerd Zellweger and Anton Burtsev (OSDI 2020, pp. 21–39). [RedLeaf:
  Isolation and Communication in a Safe Operating System][redleaf20]. Source
  checked 2026-12-03: [rref.rs][redleaf-rref], [heap.rs][redleaf-heap],
  [shadow/bdev][redleaf-shadow-bdev], [shadow/nvme][redleaf-shadow-nvme],
  [shadow/net][redleaf-shadow-net], [nvme][redleaf-nvme],
  [ixgbe][redleaf-ixgbe].
- Yuke Peng, Hongliang Tian, Junyang Zhang, Ruihan Li, Chengjun Chen,
  Jianfeng Jiang, Jinyi Xian, Xiaolin Wang, Chenren Xu, Diyu Zhou, Yingwei
  Luo, Shoumeng Yan and Yinqian Zhang (USENIX ATC 2025, pp. 307–323).
  [Asterinas: A Linux ABI-Compatible, Rust-Based Framekernel OS with a Small
  and Sound TCB][asterinas25] · [arXiv:2506.03876][asterinas-arxiv] ·
  [USENIX ;login: overview (2025-06-17)][asterinas-login] ·
  [Verus verification update (2025-02-13)][asterinas-verus]. Source checked
  2026-12-03: [dma/util.rs][asterinas-dma-util],
  [iommu/dma_remapping][asterinas-iommu], [panic.rs][asterinas-panic],
  [oops.rs][asterinas-oops].
- Linux kernel CNA records (checked 2026-12-03):
  [CVE-2025-68260][cve-2025-68260] ([fix commit 3e0ae02][binder-fix]),
  [CVE-2025-71181][cve-2025-71181], [CVE-2026-23194][cve-2026-23194],
  [CVE-2026-43433][cve-2026-43433], [CVE-2026-43434][cve-2026-43434],
  [CVE-2026-64467][cve-2026-64467].

[theseus20]: https://files.usenix.org/s3fs-public/cdn/osdi20-boos.pdf
[theseus-mapper]: https://github.com/theseus-os/Theseus/blob/theseus_main/kernel/memory/src/paging/mapper.rs
[theseus-swap]: https://github.com/theseus-os/Theseus/blob/theseus_main/kernel/crate_swap/src/lib.rs
[theseus-iommu]: https://github.com/theseus-os/Theseus/blob/theseus_main/kernel/iommu/src/lib.rs
[theseus-ixgbe]: https://github.com/theseus-os/Theseus/blob/theseus_main/kernel/ixgbe/src/lib.rs
[redleaf20]: https://files.usenix.org/s3fs-public/cdn/osdi20-narayanan_vikram.pdf
[redleaf-rref]: https://github.com/mars-research/redleaf/blob/master/interface/src/rref/rref.rs
[redleaf-heap]: https://github.com/mars-research/redleaf/blob/master/kernel/src/heap.rs
[redleaf-shadow-bdev]: https://github.com/mars-research/redleaf/blob/master/domains/usr/shadow/bdev/src/lib.rs
[redleaf-shadow-nvme]: https://github.com/mars-research/redleaf/blob/master/domains/usr/shadow/nvme/src/lib.rs
[redleaf-shadow-net]: https://github.com/mars-research/redleaf/blob/master/domains/usr/shadow/net/src/lib.rs
[redleaf-nvme]: https://github.com/mars-research/redleaf/blob/master/lib/devices/nvme/src/lib.rs
[redleaf-ixgbe]: https://github.com/mars-research/redleaf/blob/master/lib/devices/ixgbe/src/lib.rs
[asterinas25]: https://www.usenix.org/system/files/atc25-peng-yuke.pdf
[asterinas-arxiv]: https://arxiv.org/abs/2506.03876
[asterinas-login]: https://www.usenix.org/publications/loginonline/asterinas-rust-based-framekernel-reimagine-linux-2020s
[asterinas-verus]: https://asterinas.github.io/2025/02/13/towards-practical-formal-verification-for-a-general-purpose-os-in-rust.html
[asterinas-dma-util]: https://github.com/asterinas/asterinas/blob/main/ostd/src/mm/dma/util.rs
[asterinas-iommu]: https://github.com/asterinas/asterinas/blob/main/ostd/src/arch/x86/iommu/dma_remapping/mod.rs
[asterinas-panic]: https://github.com/asterinas/asterinas/blob/main/ostd/src/panic.rs
[asterinas-oops]: https://github.com/asterinas/asterinas/blob/main/kernel/core/src/thread/oops.rs
[cve-2025-68260]: https://www.cve.org/CVERecord?id=CVE-2025-68260
[binder-fix]: https://github.com/torvalds/linux/commit/3e0ae02ba831da2b707905f4e602e43f8507b8cc
[cve-2025-71181]: https://www.cve.org/CVERecord?id=CVE-2025-71181
[cve-2026-23194]: https://www.cve.org/CVERecord?id=CVE-2026-23194
[cve-2026-43433]: https://www.cve.org/CVERecord?id=CVE-2026-43433
[cve-2026-43434]: https://www.cve.org/CVERecord?id=CVE-2026-43434
[cve-2026-64467]: https://www.cve.org/CVERecord?id=CVE-2026-64467
