# Isolation candidates for Tembrafo

These candidates apply the [R07, R08 and R10 findings](research.md) to
Tembrafo's working assumptions: an
[interactive workstation](../../decision-log.md#2026-11-30---target-an-interactive-workstation)
with [hostile applications and faulty drivers](../../decision-log.md#2026-11-30---threat-model-hostile-applications-faulty-drivers)
and [native programs first](../../decision-log.md#2026-11-30---native-programs-first-foreign-binaries-deferred).
All proposals below are open candidates, not accepted decisions. R05
(Singularity), R06 (seL4) and R09 (CHERI) have not yet been evaluated.

## What R07, R08 and R10 settle and leave open

None of the three Rust systems alone satisfies Tembrafo's threat model:

- **Theseus (R07)** assumes single-operator safe-Rust software in a single
  address space and single privilege level, disables IOMMU translation in
  source, exposes `&T`/`&mut T` over MMIO, and failed 31% of injected
  hardware-fault recoveries (mostly from synchronous-only unwind tables). Its
  reusable contribution is **state-spill discipline** (opaque exportation and
  separating hardware-required static state) for component replacement.
  [Theseus findings](research.md#theseus-r07)
- **RedLeaf (R08)** adds language-based **fault-isolation domains**, private
  heap reclamation without destructors, `RRef` shared-heap ownership tracking
  and zero-copy shadow restart (124-cycle proxy calls, 279-cycle shadow calls
  on Haswell). However, it runs applications in ring 0 without hardware
  address spaces, leaves 66.1% of linked code in its TCB (including `unsafe`
  device crates), uses no IOMMU, and evaluated recovery only on an in-memory
  block device rather than a DMA driver.
  [RedLeaf findings](research.md#redleaf-r08)
- **Asterinas (R10)** keeps hardware MMU isolation for hostile applications
  and IOMMU DMA/interrupt remapping for untrusted peripherals while shrinking
  its kernel memory-safety TCB to 14.0% (10.6 KLoC LCS) through `OSTD`'s
  untyped memory and safe policy injection. However, it provides no
  intra-kernel driver-domain isolation or restart (a driver panic halts by
  default or causes an oops), maps all PCI devices through one shared IOMMU
  page table, and still has an unimplemented IOTLB flush on DMA unmap. The
  2025–2026 Linux `rust_binder` CVEs confirm that forbidding `unsafe` in
  drivers prevents `CVE-2025-68260`-style memory corruption, while logic,
  TOCTOU and locking bugs (`CVE-2026-43433`, `CVE-2026-43434`,
  `CVE-2025-71181`) still cross boundaries inside a shared kernel privilege
  domain. [Asterinas findings](research.md#asterinas-r10) ·
  [Linux Rust CVEs](research.md#rust-cves-in-linux)

## Candidate isolation layers

- **Hostile applications: hardware address spaces (MMU) as the leading
  candidate.** Tembrafo's threat model treats applications as hostile, not
  merely buggy. Running hostile apps in ring 0 as in Theseus or RedLeaf would
  require trusting a compiler/verifier toolchain for every binary, solving
  CPU/memory denial of service inside the kernel address space, and ruling out
  unsafe native or third-party code later. Asterinas's single-core VM numbers
  show hardware user/kernel separation does not prevent Linux-parity syscall
  and I/O performance, and RedLeaf's own batch-32 ixgbe and NVMe measurements
  show crossing cost amortizes under batching. Keep language-only application
  isolation open only until R05 (Singularity), R06 (seL4), R25 (side
  channels) and the local workstation boundary probe provide direct evidence.
- **Kernel memory-safety core: adopt `OSTD`-style untyped memory and safe
  policy injection.** Regardless of whether services and drivers run in-kernel
  or in separate processes, Tembrafo's privileged core should:
  1. Never construct Rust `&T`/`&mut T` references over DMA or MMIO memory
     (closing the soundness flaw in Theseus's `MappedPages` and RedLeaf's raw
     `RRef` DMA pointers). Use copy-based POD access (`UFrame`/`USegment`
     with `VmReader`/`VmWriter` semantics) for externally modifiable pages.
  2. Partition I/O memory and ports into sensitive core-device ranges (APIC,
     IOMMU) versus peripheral ranges via firmware tables (ACPI) before
     exposing MMIO/PIO handles.
  3. Apply Asterinas's **safe policy injection** pattern to Tembrafo's own
     policy experiments (I01 caching, I13 discardable memory, I10 scheduling):
     keep policy in safe code while a minimal mechanism enforces safety
     invariants at the boundary (unused-frame checks, single-CPU task
     execution, slab lifetime checks).
  4. Plan dynamic UB checking (`KernMiri`-style) early on the unsafe core;
     treat full formal proof (like `vostd`/Verus or seL4) as a separate
     cost/benefit comparison after R06.
- **Faulty drivers and DMA: per-device IOMMU + explicit quiescence, comparing
  language domains against hardware processes/driver VMs.** None of R07/R08/R10
  isolates DMA between peripherals or proves DMA has stopped before freeing a
  failed driver's buffers. For Tembrafo's faulty-driver threat model, every
  native driver model needs **per-device IOMMU domains** (not Asterinas's
  single global IOMMU page table) and **synchronous IOTLB invalidation or
  device reset** before returning DMA-mapped frames to the general frame
  allocator (closing Asterinas's `unmap_dma_remap` `FIXME`). On top of that
  hardware boundary, compare two driver-execution candidates in the upcoming
  driver-containment step (I15, R08):
  - *Native safe-Rust driver domains (RedLeaf + OSTD hybrid):* low call
    overhead (~124–297 cycles on Haswell), clean private-heap reclamation and
    shadow restart for native Rust drivers written over safe `OSTD`-like
    MMIO/DMA primitives (shrinking RedLeaf's 66.1% TCB). Requires safe-Rust
    drivers and a trusted compiler/IDL.
  - *Hardware-isolated driver processes or driver VMs:* higher crossing cost
    (amortizable by batching as in RedLeaf's batch-32 ixgbe and NVMe tests),
    but directly supports unsafe, C/C++ or reused stacks such as Mesa NVK or
    a Linux GPU driver VM. [GPU driver inventory](../gpu/research.md#what-a-geforce-driver-needs-from-the-os)
- **State spill minimization for replaceable services (I07, R07).** Apply
  Theseus's opaque exportation selectively: keep per-client progress and
  reclaimable handles in clients or shadow state so restarting a faulty
  service does not force cascading client crashes, while accepting that
  unavoidable hardware/async state (DMA descriptor rings, pending device
  queues) cannot be exported and must instead have an explicit reset path.

## Bearing on the revocation model

The [Rust revocation model](../../experiments/revocation/README.md) catches a
live CPU borrow across discard and a double completion, but accepts two bugs:
`drop_in_flight` (dropping a region while a device request is outstanding)
and `wrong_region` (delivering region A's completion to region B). RedLeaf
and Asterinas clarify both gaps and bound what safe Rust types alone can
guarantee:

- **`drop_in_flight`:** RedLeaf's `RRef` move semantics transfer mutable
  buffer ownership from the client to the driver during submission, which
  stops the *client* from dropping or mutating an in-flight buffer. That
  supports the revocation model's candidate fix of handing buffer ownership
  to a runtime/driver in-flight registry until completion. However, RedLeaf's
  actual implementation exposes the deeper half of the gap: on driver crash,
  `drop_domain()` frees driver-owned `RRef`s without resetting the device or
  waiting for DMA quiescence, and Asterinas's `DmaStream::drop` currently
  unmaps without an IOTLB flush. Moreover, safe Rust allows `mem::forget`, so
  no soundness argument can rely on a token's `Drop` running to stop DMA.
  Closing `drop_in_flight` therefore requires two layers: (1) moving the
  buffer's untyped `UFrame`/`USegment` ownership into a kernel/runtime
  in-flight table so clients cannot drop it, and (2) withholding frame
  recycling until a trusted hardware event—either device completion or
  device reset followed by IOMMU unmap and synchronous IOTLB flush.
- **`wrong_region`:** RedLeaf eliminates untyped client `Completion` tokens
  by holding each submitted `RRef` directly in the driver's queue-slot table
  (`blkreq_rrefs[cq_idx]`, `transmit_rrefs[tx_index]`) and returning the
  completed `RRef` itself. A Tembrafo revocation model can adopt the same
  principle: bind each in-flight buffer to a runtime-owned request/generation
  entry so completion returns or unlocks that specific buffer rather than
  decrementing a bare counter on an arbitrary caller-supplied `Region`. Even
  then, a faulty driver or device can report a forged or stale `cq_idx`
  (RedLeaf's `nvme` crate even comments out `assert_eq!(cid, cq_idx)`), so
  hardware containment still needs per-device IOMMU isolation plus checking
  that a completion matches an active submission for that device before
  recycling the buffer.
- **Immutable DMA writes (`&RRef`):** RedLeaf relies on immutable cross-domain
  borrows (`&RRef`) so a shadow driver can retry a failed write zero-copy.
  For real DMA hardware, unwinding a crashed driver and returning `&RRef` to
  the caller is safe *only* if the device is first quiesced or unmapped from
  the IOMMU—otherwise a still-active device can read the buffer after the
  caller reclaims mutable access or frees it.

## Open questions for the next steps

- **R05 (Singularity), R06 (seL4) and R09 (CHERI):** Which isolation
  guarantees require verified kernel capability enforcement (seL4) or
  hardware memory tagging/capabilities (CHERI/MIE/ChkTag) beyond Rust + MMU +
  IOMMU, and what does capability revocation cost?
- **Workstation boundary probe:** On Tembrafo's Ryzen 7 5800X3D (rather than
  RedLeaf's 2014 Haswell or Asterinas's PCID-disabled single-core VM), what
  are the actual costs of a same-address-space call, a syscall round trip,
  an address-space switch with and without PCID, and a cross-core message?
- **Driver containment and recovery (I15, R08):** How does extending
  [experiments/revocation/model.rs](../../experiments/revocation/model.rs) to
  close `drop_in_flight` and `wrong_region` map onto PCIe Function Level
  Reset (FLR), IOMMU IOTLB invalidation latency, and driver-VM recovery for
  the workstation's NVMe, NIC and RTX 3070 Ti?
