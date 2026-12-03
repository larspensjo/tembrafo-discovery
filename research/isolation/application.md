# Isolation candidates for Tembrafo

These candidates apply the [R07, R08 and R10 findings](research.md) to
Tembrafo's working assumptions: an
[interactive workstation](../../decision-log.md#2026-11-30---target-an-interactive-workstation)
with [hostile applications and faulty drivers](../../decision-log.md#2026-11-30---threat-model-hostile-applications-faulty-drivers)
and [native programs first](../../decision-log.md#2026-11-30---native-programs-first-foreign-binaries-deferred).
All proposals below are open candidates, not accepted decisions. R05
(Singularity), R06 (seL4) and R09 (CHERI) have not yet been evaluated.

## What R07, R08 and R10 settle and leave open

None of the three Rust systems alone satisfies Tembrafo's threat model
([system comparison](research.md#comparison-of-the-rust-systems)):

- **Theseus (R07)** contributes **state-spill discipline** (opaque
  exportation and separating hardware-required static state) for component
  replacement, but assumes single-operator safe-Rust software in SAS/SPL
  without IOMMU isolation and recovered 69% of targeted hardware-fault
  injections. [Theseus findings](research.md#theseus-r07)
- **RedLeaf (R08)** contributes language-based **fault-isolation domains**,
  destructor-free private-heap reclamation, `RRef` ownership transfer and a
  zero-copy shadow-restart design, but runs in ring 0 without hardware
  address spaces or IOMMU and implemented/tested recovery only on an
  in-memory block device. [RedLeaf findings](research.md#redleaf-r08)
- **Asterinas (R10)** keeps MMU process isolation and IOMMU DMA/interrupt
  remapping while confining `unsafe` to `OSTD` through untyped memory and
  safe policy injection, but lacks intra-kernel driver restart and (in pinned
  source `33c8792`) uses one global IOMMU page table without an IOTLB flush
  on unmap. The Linux `rust_binder` CVEs illustrate both sides: moving
  `unsafe` out of drivers moves `CVE-2025-68260`-style memory-corruption
  invariants into the audited core, while VMA-ownership, double-fetch TOCTOU
  and locking bugs (`CVE-2026-43434`, `CVE-2026-43433`, `CVE-2025-71181`)
  still affect safe Rust kernel services.
  [Asterinas findings](research.md#asterinas-r10) ·
  [Linux Rust CVEs](research.md#rust-cves-in-linux)

## Candidate isolation layers

- **Hostile applications: hardware address spaces (MMU) as the leading
  candidate.** Tembrafo's threat model treats applications as hostile, not
  merely buggy. Running hostile apps in ring 0 as in Theseus or RedLeaf would
  require trusting a compiler/verifier toolchain for every binary, bounding
  CPU/memory denial of service inside the kernel address space, and ruling
  out unsafe native or third-party code later. Keep language-only application
  isolation open until R05 (Singularity), R06 (seL4), R25 (side channels) and
  the local workstation boundary probe provide direct evidence.
- **Kernel memory-safety core: adopt `OSTD`-style untyped memory, copy-once
  user validation, and safe policy injection.** Regardless of whether
  services and drivers run in-kernel or in separate processes, Tembrafo's
  privileged core should:
  1. Never construct Rust `&T`/`&mut T` references over DMA or MMIO memory
     (closing the soundness flaw noted in Theseus's `MappedPages` and
     RedLeaf's raw `RRef` DMA pointers). Use copy-based POD access
     (`UFrame`/`USegment` with `VmReader`/`VmWriter` semantics) for
     externally modifiable pages.
  2. **Copy user data once, then validate.** `CVE-2026-43433` and
     `CVE-2026-43434` occurred inside Linux—which already uses hardware
     address spaces—when a kernel service trusted user-addressable VMAs and
     re-read copied offsets. A copy-based `VmReader` alone does not prevent
     double-fetch TOCTOU or stale VMA lookups; privileged services must
     validate mapping ownership and parse from kernel-private copies.
  3. Partition I/O memory and ports into sensitive core-device ranges (APIC,
     IOMMU) versus peripheral ranges via firmware tables (ACPI) before
     exposing MMIO/PIO handles.
  4. Apply Asterinas's **safe policy injection** pattern to Tembrafo's policy
     candidates (I01 caching, I13 discardable memory, I10 intent-based
     allocation): keep policy in safe code while a minimal mechanism enforces
     safety invariants at the boundary (unused-frame checks, single-CPU task
     execution, slab lifetime checks).
  5. Plan dynamic UB checking (`KernMiri`-style) early on the unsafe core;
     treat full formal proof (like `vostd`/Verus or seL4) as a separate
     cost/benefit comparison after R06.
- **Faulty drivers and DMA: per-device IOMMU + explicit quiescence, comparing
  language domains against hardware processes/driver VMs.** None of R07/R08/R10
  isolates DMA between peripherals or proves DMA has stopped before freeing a
  failed driver's buffers. For Tembrafo's faulty-driver threat model, every
  native driver model needs **per-device IOMMU domains** (not Asterinas's
  single global IOMMU page table) and **synchronous IOTLB invalidation or
  device reset** before returning DMA-mapped frames to the general frame
  allocator. On top of that hardware boundary, compare two driver-execution
  candidates in the driver-containment step (I15, R08):
  - *Native safe-Rust driver domains (RedLeaf + OSTD hybrid):* combines
    RedLeaf's low-overhead proxy calls (124–297 cycles on Haswell) and paper
    design for private-heap reclamation and shadow restart (built only for
    `membdev` in RedLeaf) with `OSTD`-like safe MMIO/DMA primitives to shrink
    RedLeaf's 66.1% TCB. Requires safe-Rust drivers and a trusted
    compiler/IDL.
  - *Hardware-isolated driver processes or driver VMs:* higher boundary
    crossing cost (to be measured on the workstation probe and tested with
    batching), but directly supports unsafe, C/C++ or reused stacks such as
    Mesa NVK or a Linux GPU driver VM.
    [GPU driver inventory](../gpu/research.md#what-a-geforce-driver-needs-from-the-os)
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
  buffer ownership from the client to the driver during submission, stopping
  the *client* from dropping or mutating an in-flight buffer. However,
  RedLeaf's prototype exposes the deeper half of the gap: `drop_domain()`
  frees driver-owned `RRef`s without resetting the device or checking
  `borrow_count`, and Asterinas's `DmaStream::drop` currently unmaps without
  an IOTLB flush. Moreover, safe Rust allows `mem::forget`, so no soundness
  argument can rely on a token's `Drop` running to stop DMA. Closing
  `drop_in_flight` therefore requires two layers: (1) moving the buffer's
  untyped `UFrame`/`USegment` ownership into a kernel/runtime in-flight table
  so clients cannot drop it, and (2) withholding frame recycling until a
  trusted hardware event—either device completion or device reset followed by
  IOMMU unmap and synchronous IOTLB flush.
- **`wrong_region`:** Holding each in-flight buffer inside a runtime-owned
  request entry avoids untyped client completion tokens, **only if completion
  matches the device-reported command identifier against an active submission
  for that device**. RedLeaf's NVMe `RRef` path is a counterexample:
  `submit_request_rref` stores each buffer in `blkreq_rrefs[cur_idx]` and
  sets `cid = cur_idx`, but `NvmeCompletionQueue::complete()` returns its own
  completion-queue head `cq_entry = self.i`, and `submit_and_poll_rref` and
  `poll_rref` pop `blkreq_rrefs[cq_idx]` without reading `entry.cid` (whereas
  `check_io` and `check_io_raw` do index by `entry.cid`). Because NVMe
  processes non-fused commands independently without completion-order
  guarantees and identifies completions by `(SQID, CID)`
  ([NVMe Base Spec 2.1, §§3.4.1, 4.2](research.md#sources)), out-of-order
  completions on RedLeaf's `RRef` path hand back a buffer whose DMA is still
  outstanding—combining `wrong_region` with `drop_in_flight`.
  [RedLeaf DMA and NVMe findings](research.md#drivers-dma-domain-reclamation-and-in-flight-recovery)
- **Immutable DMA writes (`&RRef`):** RedLeaf relies on immutable cross-domain
  borrows (`&RRef`) so a shadow driver can retry a failed write zero-copy.
  For real DMA hardware, unwinding a crashed driver and returning `&RRef` to
  the caller is safe *only* if the device is first quiesced or unmapped from
  the IOMMU—otherwise a still-active device can read the buffer after the
  caller reclaims mutable access or frees it.

## Open questions for the next steps

- **R05 (Singularity), R06 (seL4) and R09 (CHERI):** Which isolation
  guarantees require verified kernel capability enforcement (seL4) or
  hardware capabilities/memory tagging (CHERI, Apple MIE, x86 ChkTag) beyond
  Rust + MMU + IOMMU, and what does capability revocation cost?
- **Workstation boundary probe:** On Tembrafo's Ryzen 7 5800X3D (rather than
  RedLeaf's 2014 Haswell or Asterinas's PCID-disabled single-core VM), what
  are the actual costs of a same-address-space call, a syscall round trip,
  an address-space switch with and without PCID, and a cross-core message?
- **Driver containment and recovery (I15, R08):** How does extending
  [experiments/revocation/model.rs](../../experiments/revocation/model.rs) to
  close `drop_in_flight` and `wrong_region` map onto PCIe Function Level
  Reset (FLR), IOMMU IOTLB invalidation latency, and driver-VM recovery for
  the workstation's NVMe, NIC and RTX 3070 Ti?
