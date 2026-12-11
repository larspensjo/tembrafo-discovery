# Isolation candidates for Tembrafo

These candidates apply the isolation findings to Tembrafo's working
assumptions: an
[interactive workstation](../../decision-log.md#2026-11-30---target-an-interactive-workstation)
with [hostile applications and faulty drivers](../../decision-log.md#2026-11-30---threat-model-hostile-applications-faulty-drivers)
and [native programs first](../../decision-log.md#2026-11-30---native-programs-first-foreign-binaries-deferred).
The findings are the [Rust systems R07, R08 and R10](research.md) and the
earlier foundations [Singularity (R05)](singularity.md), [seL4 (R06)](sel4.md)
and [CHERI (R09)](cheri.md), plus the
[device recovery evidence](device-recovery.md) for the workstation's
devices. Two outcomes are settled owner decisions:
[safe Rust and tested permission rules before proof for the kernel core](../../decision-log.md#2026-12-03---assure-the-kernel-core-with-safe-rust-and-tests-before-proof),
and [hardware walls first for every application, with the same interface on
both application paths](../../decision-log.md#2026-12-03---two-application-paths-hardware-walls-first).
Everything else below is an open candidate. A verdict for each component
class waits for the workstation boundary probe and the R25 side-channel
findings.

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

## What R05, R06 and R09 change

Scoped verdict of 2026-12-03, by candidate layer. Statements marked
*inference* are this project's reasoning, not published findings.
[Foundation comparison](research.md#comparison-of-the-foundation-systems)

- **Hostile applications: the MMU stays the leading candidate, and the
  language-only alternative narrows.** Singularity shows what isolating
  hostile code by language alone required. The OS compiled every program
  itself from verifiable bytecode at install time, and trusted that compiler
  (Bartok), the runtime and the garbage collector. Unsafe code and C++ could
  not run at all. DMA, resource exhaustion and side channels stayed open,
  and the authors added MMU protection domains as defence in depth.
  [Singularity trusted base](singularity.md#trusted-base-and-what-it-leaves-open)
  *Inference:* a native binary carries no checkable safety evidence, so
  isolating it by language would trust whatever compiler the attacker
  chose. Language isolation therefore needs a checked format. Its safety
  argument rests on the verifier or output checker, not on where
  compilation runs: Verve checked every compiled instruction and did not
  trust its compiler ([Verve](singularity.md#later-outcomes)). Local
  compilation remains the owner's candidate. Singularity's exclusion of C++
  followed from its verifiable MSIL, not from checked formats in general:
  Emscripten compiles C and C++ to WebAssembly
  ([Emscripten](https://emscripten.org/docs/introducing_emscripten/about_emscripten.html),
  checked 2026-12-04). Source compatibility
  and the verifier's guarantees must therefore be evaluated per format.
  Singularity's cost evidence favours language isolation for
  communication-heavy work. On a three-process file benchmark, hardware
  boundaries added 33.0–37.7% against SIPs with paging disabled, or
  25.1–29.6% against SIPs with paging on, while language safety checks cost
  4.7%. Those figures come from a 2006 CPU without tagged TLBs, so they
  motivate the boundary probe rather than settle it.
  [Singularity costs](singularity.md#costs)
  CHERI could give hardware-enforced compartments inside one address space
  (632 cycles per crossing against about 41,000 for a process sandbox on a
  100 MHz FPGA), but no x86 implementation exists.
  [CHERI crossing cost](cheri.md#delegation-compartments-and-cost)
- **Kernel core: Rust covers part of what seL4 had to prove.** seL4's
  authors judge that a type-safe language covers part of the low-level
  memory and typing invariants. The invariants that took most proof effort,
  such as safe deletion through the derivation tree and reply-capability
  rules, are algorithmic and need proof or testing.
  [What type safety could cover](sel4.md#what-the-proofs-establish)
  An `OSTD`-style Rust core therefore bounds memory safety, not authority
  correctness. Singularity's garbage collector was 48% of its kernel's unsafe
  code; *inference:* a Rust core without a collector avoids its largest
  unsafe component. Full proof is not a near-term option: seL4 cost about 20
  person-years for 8,700 lines of C, and one API change cost 17% of the
  original effort. Its unverified parts still produced defects in 2026,
  including an x86 crash any thread could trigger in verified configurations.
  [Outside the verified boundary](sel4.md#outside-the-verified-boundary)
  Treat seL4's integrity and authority-confinement theorems as the
  *specification* for Tembrafo's capability layer and check them by property
  tests or model checking, as the seed's R06 experiment proposes. Compare
  selective proof, such as Verus on the capability core, only after that.
  *Accepted by the owner on 2026-12-03.*
  [Decision log](../../decision-log.md#2026-12-03---assure-the-kernel-core-with-safe-rust-and-tests-before-proof)
- **Faulty drivers and DMA: none of the six systems makes DMA safe.**
  Singularity called DMA "the only unsafe aspect" of its driver interface.
  seL4's proofs assume DMA devices are absent or well behaved. Its IOMMU
  support is outside every verified configuration, and until 17.0.0
  (2026-10-30) VT-d unmap did not invalidate the IOMMU caches. CHERI leaves
  devices outside the capability model and still needs an IOMMU.
  [seL4 drivers](sel4.md#drivers-and-dma) ·
  [CHERI DMA](cheri.md#drivers-and-dma)
  This strengthens the existing precondition of per-device IOMMU domains with
  synchronous invalidation or device reset before reuse. The owner's review
  of 2026-12-04 splits that precondition into two questions:
  - *When may the old frame be released?* A completion covers only its
    own command. On the IOMMU side, the AMD specification gives a
    procedure for reclaiming pages that devices could reach:
    1. Mark the entries not present.
    2. Issue the page invalidations.
    3. Wait for a `COMPLETION_WAIT` command to finish. After that, "the
       IOMMU is designed to ensure that there are no transactions in flight
       anywhere in the system fabric that read or write the invalidated
       pages" (§2.4.1).

    The IOMMU must push already-translated DMA writes to the host bridge
    before it signals completion. Tearing down a whole domain also requires
    invalidating the device table entries and the IOTLBs of any device that
    caches translations itself (§2.4.4).
    ([AMD I/O Virtualization Technology (IOMMU) Specification, rev. 3.05, January 2020](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/specifications/48882_IOMMU.pdf))
  - *When may a queue or an I/O address be reused?* A device with queued
    work can issue DMA again if the same I/O address is remapped. This
    needs device-specific evidence. The NVMe, PCIe and AMD IOMMU
    specifications do not define queue-completion semantics for the I225-V
    or the RTX 3070 Ti, so a device without an available reset or
    completion contract gets an unresolved verdict.

  Three findings add to it:
  - *No seL4 route on this PC.* seL4 has an Intel VT-d driver but no AMD
    IOMMU driver, and does not support AMD-V. On the Ryzen workstation it
    could isolate neither DMA nor driver VMs, and only its single-core
    C-level proof would apply. *Inference:* unless a host OS such as Linux
    keeps ownership of the IOMMU, the AMD IOMMU code will be Tembrafo's own
    unverified, trusted code.
  - *Declared, exclusive device resources.* Singularity drivers declare
    their I/O ranges in a manifest, the kernel checks exclusive assignment at
    install and start, and the bounds checks cost under 0.6% on disk reads.
    This fits the `IoMem`/`IoPort` partition already proposed.
  - *User-level drivers can be fast with shared queues.* seL4's sDDF and
    LionsOS used less CPU than Linux at the same network load, but they trust
    the driver and the device. That supports keeping hardware-isolated driver
    processes in the comparison and leaves their containment untested.
- **Replaceable services: sealing complements state-spill discipline.**
  Singularity frees a terminated process without collection because no
  process holds references into another. The price is more processes per
  request and harder resource accounting.
  [Singularity reclamation](singularity.md#delegation-revocation-and-reclamation)

## Candidate isolation layers

- **Hostile applications: hardware address spaces (MMU) as the leading
  candidate.** Tembrafo's threat model treats applications as hostile, not
  merely buggy. Running hostile apps in ring 0 as in Theseus or RedLeaf would
  require trusting a compiler/verifier toolchain for every binary, bounding
  CPU/memory denial of service inside the kernel address space, and ruling
  out unsafe native or third-party code later. After R05, keep language-only
  isolation open only for code that arrives in a checked format whose
  verifier Tembrafo trusts, wherever it was compiled, and revisit the boundary once R25 (side channels) and the local
  workstation boundary probe provide direct evidence.
  [What R05, R06 and R09 change](#what-r05-r06-and-r09-change)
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
  5. Plan dynamic UB checking (`KernMiri`-style) early on the unsafe core.
     For the capability layer, test seL4-style integrity and authority
     confinement as properties before weighing selective proof
     (`vostd`/Verus); R06 puts full seL4-style proof out of near-term reach.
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

*Both candidate fixes below were tested on 2026-12-04; see
[driver containment and recovery](#driver-containment-and-recovery-i15-r08).*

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
  ([NVMe Base Specification 2.3, §§3.4.1, 4.2](https://nvmexpress.org/wp-content/uploads/NVM-Express-Base-Specification-Revision-2.3-2025.08.01-Ratified.pdf);
  the R08 finding read the same sections in
  [2.1](research.md#sources)), out-of-order
  completions on RedLeaf's `RRef` path hand back a buffer whose DMA is still
  outstanding—combining `wrong_region` with `drop_in_flight`.
  [RedLeaf DMA and NVMe findings](research.md#drivers-dma-domain-reclamation-and-in-flight-recovery)
- **Immutable DMA writes (`&RRef`):** RedLeaf relies on immutable cross-domain
  borrows (`&RRef`) so a shadow driver can retry a failed write zero-copy.
  For real DMA hardware, unwinding a crashed driver and returning `&RRef` to
  the caller is safe *only* if the device is first quiesced or unmapped from
  the IOMMU—otherwise a still-active device can read the buffer after the
  caller reclaims mutable access or frees it.

seL4 and CHERI show two ways to make reuse safe, and neither reaches into a
device:

- **Whole-region reclamation by a local check (seL4).** Allocating from
  untyped memory and resetting it are different operations. While objects
  in a region are live, a further retype still succeeds and allocates past
  the region's watermark if space remains. Only when every child
  capability is gone does the kernel reset the watermark and reuse bytes it
  allocated before. Proved invariants make that local no-children check
  sufficient, and `Revoke` deletes the children preemptibly.
  [seL4 reuse](sel4.md#capabilities-delegation-revocation-and-reuse)
  *Candidate fix for `drop_in_flight`:* record each outstanding request
  and each device mapping as a child of its region in the runtime's
  in-flight table. Discard, like seL4's reset, then reclaims the whole
  region only when it has no children, and removing a device-mapping child
  requires an IOMMU unmap with synchronous invalidation. A property test of
  this rule must still accept new submissions to a region that has
  children. seL4's 17.0.0 fix, which made I/O page-table unmap require the
  final capability and invalidate the IOMMU caches, applies the same rule.
- **Revocation must cancel or wait for asynchronous I/O (CHERI).**
  Cornucopia's revoker holds threads at the system-call boundary, runs
  per-subsystem code for pointers the kernel keeps, and cancels the
  asynchronous I/O requests that use revoked memory. Device-held references
  cannot be swept and need device-specific revocation.
  [CHERI revocation](cheri.md#revocation-and-temporal-safety)
  *Inference:* every revocation in Tembrafo needs an inventory of the
  places that may still hold a reference, kernel queues and devices
  included, and a cancel, wait or reset action for each.
- **Per-submission completion matching for `wrong_region`.** The CHERI ISA
  describes revocable handles as a table index plus a generation counter,
  revoked by incrementing the counter ([ISA v9, §2.3.16](cheri.md#sources)).
  A region index and generation alone are not enough, because the model
  allows two outstanding requests to the same region. A duplicate
  completion for the first would then retire the second. Looking up the
  region's current generation when the completion arrives would give a
  stale completion the new generation once the device's command identifier
  has been reused. *Candidate fix:* the trusted runtime consumes exactly one
  outstanding submission per completion. It finds the submission by the
  key the device reports, such as an NVMe completion queue entry's
  submission queue and command identifiers
  ([NVMe Base Specification 2.3, §4.2, Figures 96–98](https://nvmexpress.org/wp-content/uploads/NVM-Express-Base-Specification-Revision-2.3-2025.08.01-Ratified.pdf)).
  The submission records its region and that region's generation when it
  is submitted, and the runtime rejects any completion whose key matches no
  outstanding submission. The model must also state when a key may be
  reused: after its completion is consumed, or after a reset that retires
  every outstanding submission on the queue. It should exercise duplicate,
  out-of-order and post-reset completions. Neither seL4 nor CHERI catches a
  driver that misdelivers a completion between two regions it legitimately
  holds.

## Driver containment and recovery (I15, R08)

Result of 2026-12-04. The question was what a runtime must observe, when a
driver fails with DMA outstanding, before it releases the driver's frames or
reuses its queues and I/O addresses. Evidence:
[device recovery findings](device-recovery.md) ·
[containment model](../../experiments/revocation/README.md#containment-extension-i15-r08).
Statements marked *inference* are this project's reasoning.

### What the model settles

- **Both fixes close their gaps in the model, with one refinement of the
  children rule.** A frame is held by its live device mappings, not by its
  completions. A command whose mapping has been invalidated no longer holds
  the frame. It holds its key and its I/O address. This follows the AMD
  procedure (AMD §2.4.1) and separates the owner's two questions. Only an IOMMU
  invalidation releases a frame. Completions and resets govern reuse of keys,
  queues and I/O addresses. The model left six gaps: merged submission and
  completion queues, unknown queue numbers, handles from another runtime,
  teardown, address ranges and payloads ([limits](../../experiments/revocation/README.md#containment-extension-i15-r08)).
  The capability-layer step closed them in a copy of the runtime on
  2026-12-04 and revised it after a review on 2026-12-05
  ([results](../../experiments/capability-model/README.md#item-1-closing-the-containment-gaps)).
  Later on 2026-12-05 it folded the fixed runtime into the capability
  model, with device mappings as children of frame capabilities
  ([item 3](../../experiments/capability-model/README.md#item-3-devices-in-the-capability-model)).
  Those results come from chosen scenarios, one test per gap or rule. On
  2026-12-06 random operation sequences checked the rules, the
  16-completion generation wrap and `forged_completion`
  ([verdict](#capability-layer-property-test-r06-i06-i15)). The model
  is still single-threaded and trusts IOMMU invalidation and reset evidence
  as method calls.
- **Matching needs three guards, each with a bound.** A completion must
  match the key the device reported and the generation bits in its CID, as
  Linux's NVMe driver already checks. The generation repeats after 16
  completions on one tag, so a key is safe to reuse only once no older
  completion carrying it can still arrive. The completion must also come
  from the current epoch of the completion ring, not of the submission
  queue. Before a Delete I/O Submission Queue completes, the controller may
  still post completions for that queue's commands to a completion queue
  that other submission queues can share (NVMe §5.3.4). The deleted queue's
  keys are therefore reusable only after that ring has been drained or
  replaced.
- **Remaining risk.** If the failed driver reads its own completion ring,
  it can report an unfinished command, and that command's I/O address is
  reused (`forged_completion`). *Inference:* trusted code must read
  completions from a ring that only the device and the runtime can write.
  The driver must be unable to write it directly or through a descriptor
  that names the ring's addresses. Where the host cannot establish that,
  address reuse must not depend on the driver's reports. Every I/O address
  its commands may name then stays out of use from submission until trusted
  reset evidence. Quarantine that starts when the failure is detected is too
  late for a command reported falsely before detection. The cost is the
  address ranges named by outstanding descriptors across all queues, not
  one address per command. Any stale DMA then faults in the IOMMU instead
  of landing in a new buffer.

### Verdict per device, native ownership

Here Tembrafo owns the IOMMU, interrupt remapping and the in-flight table.
Each driver runs in its own protection domain with its own IOMMU domain, and
ATS stays disabled (`DTE[I] = 0`). The old frame column applies to all three
devices only if Tembrafo's own AMD IOMMU code invalidates correctly and
leaves the device's `EX` bit clear, so no exclusion range bypasses it.

Separate domains also assume that each device is alone in its IOMMU group.
Linux's VFIO treats the group as "the minimum granularity that must be used
to ensure secure user access" ([device findings](device-recovery.md#amd-iommu-releasing-frames-and-fencing-a-device)).
On 2026-12-07 Linux on the workstation showed the groups. The SN850 is
alone in its group, and the GPU shares one only with its own audio
function. The I225-V shares one with the chipset's USB and SATA
controllers, because the B550 chipset's switch ports have no ACS. All
three devices advertise FLR, and none has an ATS or PASID capability, so
keeping ATS disabled gives up nothing on these devices (*inference*)
([device check](../../experiments/boundary-probe/README.md#bare-metal-run-on-2026-12-07)).
*Inference:* devices that share a group are fenced and recovered together.
Frame release still holds for the fenced group, but the two right-hand
columns then describe the whole group rather than one function.

| Device | Old frame released | Queue or I/O address reused | Unaffected clients restored |
| --- | --- | --- | --- |
| NVMe SSD (SN850) | Resolved: after invalidation and `COMPLETION_WAIT` | Resolved while the controller responds. A consumed completion frees its key. A successful Delete I/O Submission Queue frees the queue's keys once the host has drained the entries posted to its completion queue before the deletion completed, or deleted that queue too (NVMe §5.3.4). `CSTS.RDY = 0` after a Controller Level Reset frees all I/O queues. For an unresponsive controller, NVMe over PCIe requires FLR support (NVMe-PCIe Figure 50), and FLR starts a Controller Level Reset (NVMe-PCIe §3.3). Whether this function completes an FLR during the failure is unobserved, and the PCIe specification is unread. Quarantine the addresses meanwhile. | Partly (*inference*, applying NVMe §9.6.3's retry classes). After a Controller Level Reset ends processing of the original commands, the runtime can resubmit reads (Unrestricted Retry). It can resubmit a write (Delayed Retry) only with the original payload kept and no later write to the same blocks completed in between. Non-idempotent commands (State-Dependent Retry) return an uncertain outcome to the client. Completions are unordered (NVMe §3.1), so the runtime keeps client-visible order. |
| NIC (I225-V) | Resolved, as for the SSD | Unresolved. Intel keeps the register-level documents behind restricted access. Intel's driver disables a queue without waiting, and resets the device even when its master-disable handshake times out. Quarantine the addresses. | Yes, with lost packets (*inference*), if the network stack lives outside the driver |
| GPU (RTX 3070 Ti) | Resolved for system memory, as for the SSD. Video memory is outside the IOMMU's reach. | Unresolved. There is no public channel-completion or reset contract, and NVIDIA's reset "is not guaranteed to work in all cases". | Not after an adapter-wide reset: Windows purges all video memory, and every client recreates its device. Since WDDM 1.2 an engine reset can leave other clients' devices working unless it escalates (*inference*), and Vulkan's lost state belongs to one logical device. Whether the RTX 3070 Ti recovers from a narrower failure without loss to other clients is unresolved. |

Trusted host code in this model (*inference*):

- **IOMMU.** Tembrafo's own AMD IOMMU code: device table, page tables,
  invalidation and interrupt remapping. seL4 has no AMD IOMMU driver.
- **Completions.** The in-flight table, the completion reader and a
  completion ring that no driver can write.
- **Descriptors.** A builder or checker for device descriptors, if clients
  that share a device must stay apart. The IOMMU domain belongs to the
  device, so a driver can aim one client's command at another client's
  mapped buffer, or at the completion ring. The NVMe submission entry is
  standard. The I225-V's format is known only from Intel's driver code. A
  GPU's command streams use addresses that its own MMU translates, so GPU
  client separation stays with the GPU driver and firmware.
- **Configuration space.** Mediation of BARs, MSI-X, bus mastering, FLR
  and ATS enable.
- **Platform.** Reset sequencing and ACPI: the IVRS table, PCIe and power
  methods.

### Native ownership against a driver VM

The same failure: the driver, or the VM running it, fails with DMA
outstanding. Rows marked *inference* are this project's reasoning. The others
cite the [findings](device-recovery.md).

| Step | Native driver | Driver VM |
| --- | --- | --- |
| Stop the driver's CPU writes | Kill its process | Stop the VM's virtual CPUs |
| Fence DMA and interrupts | Keep `V` and `IV` set. Clear `IR`, `IW` and `I`. Set `IntCtl = 00b` and clear `Lint0Pass`, `Lint1Pass`, `NMIPass`, `INITPass` and `EIntPass`. Invalidate the device table entry and the domain's pages, then `COMPLETION_WAIT`. SMI has no pass bit, and only the optional SMI filter can block it (AMD Tables 9–10, §1.3.10). | The same. The domain maps all of the VM's memory. |
| Client frames the device can reach (*inference*) | Those mapped into the device's domain | None if requests are copied into VM memory, otherwise as native |
| Completion identity read by trusted code | Device-specific: NVMe entries, NIC descriptors, GPU fences | The used-ring `id` of a split virtqueue (virtio §2.7.8) or the Buffer ID of a packed one (§2.8). With `VIRTIO_F_IN_ORDER`, one entry retires a whole batch (§§2.7.9, 2.8.8), so the host must count batches rather than retire one request per entry. The failed VM wrote these entries, so they are no more trustworthy than a native driver's report. |
| Reset evidence | Device-specific, gathered by the host | The same. The guest's own evidence is not trusted. |
| Restoring clients (*inference*) | The runtime resubmits retry-safe commands from its in-flight table and reports the others as uncertain, as in the NVMe row above | The host resubmits retry-safe virtio requests to the restarted VM, after an unmeasured restart |
| Host services (*inference*) | IOMMU, interrupt remapping, configuration mediation, ACPI, power, reset | All of these, plus a hypervisor with nested paging, interrupt posting into the guest (AMD §2.2.8), virtual devices and guest firmware |

**Verdict (*inference*).** Neither model changes the device rows above. A
driver VM still needs device-specific reset evidence on the host, and the
GPU stays unresolved in both. The driver VM's gains are a device-independent
request interface towards clients, client frames kept out of the device's
reach by copying, and reuse of existing drivers, which is I15's portability
goal. Its costs are a hypervisor and a VM restart time not yet measured. For
the NVMe SSD, native ownership can establish both conditions from the public
specifications, with replay limited to retry-safe commands. For the I225-V
and the RTX 3070 Ti, a driver VM would reuse the vendor drivers but gives no
stronger recovery guarantee.

Open items from this step:

- **Capabilities observed (2026-12-07).** FLR on all three devices, no
  ATS or PASID, and the I225-V grouped with the chipset's USB and SATA
  controllers ([topology](../../environment.md#pci-topology-and-dma-isolation)).
  *Inference:* a NIC driver failure is contained to the chipset group,
  not to the NIC, unless Tembrafo accepts peer traffic behind the
  chipset, as the out-of-tree ACS override patch for Linux does; that
  choice is open. Whether
  each function completes an FLR during a failure is still unobserved.
- **Strict invalidation cost.** Measure what invalidation costs on the
  workstation. On x86, Linux defaults to lazy invalidation, which lets
  devices reach unmapped memory for a time. *Inference:* long-lived
  mappings per client keep invalidations off the per-request path, so
  strict invalidation is needed only when a frame changes owner.
- **The I225 register manual.** Intel's support staff state that the
  register details are in the I225/I226 Software User Manual, shared through
  Intel Premier Support on a business justification. The datasheet,
  document 596659, needs premium access to Intel's documentation center
  ([Intel findings](device-recovery.md#intel-i225-v)). The NIC verdict needs
  the condition under which a cleared queue-enable bit or a set
  `GIO_MASTER_DISABLE` means the device has stopped DMA. It stays open until
  that wording is available.
- **GPU engine reset.** Whether NVIDIA's driver resets single engines, and
  which clients a narrower failure affects.
- **Driver VM restart time and client replay.** Both remain unmeasured.

## Capability-layer property test (R06, I06, I15)

Result of 2026-12-06. The question was whether seL4-style integrity and
authority confinement hold in a small Rust model of capability derivation,
revocation, untyped memory and device mappings, and whether the
containment rules hold under random operation sequences. Evidence:
[items 4 to 6](../../experiments/capability-model/README.md#item-4-random-operation-sequences)
of the [capability model](../../experiments/capability-model/README.md).
The results come from a model, not a kernel. Statements marked
*inference* are this project's reasoning.

- **No property broke in the model.** 4 million random steps in two
  configurations found no integrity or confinement violation. No frame
  was reclaimed while mapped, no I/O address was reused while a command
  named it, and no completion retired more than the one command it
  reported. The check compares each step with the harness's own record of
  capabilities, memory and the simulated device's work, not with the
  model's tables. Over 1,500 command identifiers were reused past the
  4-bit generation wrap, 184 of them for frames from untyped regions with
  disjoint memory, and none retired the wrong command.
- **The test can fail.** It caught 26 of the 28 rule mutants tried,
  each within 1,037 steps: ten of item 2's nineteen, item 3's sixteen, and
  two added after the review of 2026-12-06. The nine item 2 mutants that
  were not ported were not tried. It also caught the `forged_completion` path, in a
  configuration where at most one command is ever outstanding. The two it
  missed remove the ring check and the generation check. With an honest
  device and the drain and reset rules, no stale or misdirected completion
  exists for them to stop. *Inference:* under the threat model, which
  trusts device firmware, both are defence in depth. They matter against
  a faulty device or a driver that writes the ring, and item 3's chosen
  scenarios still test them.
- **What enforces what.** The compiler keeps capabilities, mappings and
  commands unforgeable and the model's memory sound. It does not enforce
  who acts, and it enforces none of the 19 rules: every mutant compiled.
  All 19 are run-time checks that only tests guard. This matches seL4's
  experience that a type-safe language covers part of the memory and
  typing invariants, but not the authority invariants
  ([TOCS 2014, §4.9](sel4.md#what-the-proofs-establish)).
- **One gap outside the properties.** Reset evidence returns a lost
  write's bytes to whichever subject presents the device capability. In
  58 cases the bytes went to a subject that neither submitted the write
  nor held Read to its frame. That breaks confidentiality, not integrity
  or confinement, and item 3's limits predicted it. *Proposal:* return
  the bytes only to the submitter, or only to a subject that holds Read
  to the frame.
- **Still open.** `forged_completion`: the random test now detects it, but
  no rule closes it. Trusted code must still read completions from a ring
  the driver cannot write ([containment verdict](#driver-containment-and-recovery-i15-r08)).

**Verdict.** The type system enforces unforgeable capabilities and nothing
about authority. Derivation, revocation, untyped reset, mapping removal,
address quarantine, completion matching and reset evidence all need
run-time checks guarded by tests. In the model, those tests held under
random sequences and caught 26 of the 28 rule mutants tried. The two they
missed need a stale or misdirected completion, which the honest device
never produces, and nine of item 2's mutants were not tried.
*Inference:* the model does not yet justify weighing selective proof.
None of the
[decision's revisit conditions](../../decision-log.md#2026-12-03---assure-the-kernel-core-with-safe-rust-and-tests-before-proof)
is met. The tests bounded every defect they found, and the model is not
the kernel's capability core. It does name the narrow target a proof
would weigh: the reset invariant. A region resets only when no
capability, mapping included, descends from its untyped capability, and a
mapping's removal invalidates the translation first (rules 3 to 6, 12, 13
and 16). Every reclaim depends on it, and the compiler enforces none of
it. The harness's record can serve as a differential oracle against the
kernel's capability code once that exists.

## Boundary probe (R05, R06)

Result of 2026-12-06. The question was what each isolation boundary costs
on the workstation's Ryzen 7 5800X3D, which can be crossed on every
request, and what a capability check adds to a system call. Evidence:
the [boundary probe](../../experiments/boundary-probe/README.md), a small
Rust UEFI kernel run under QEMU with WHPX, and a native Windows
cross-check on the same machine. Statements marked *inference* are this
project's reasoning.

The threshold and workload are this session's own choice, recorded as
reversible: a crossing is cheap enough per request if it costs at most
1 % of the per-request CPU budget, judged at one million 4 KiB reads per
second on one core (1 µs per request, so 10 ns). For any other rate, a
crossing that costs c takes 1 % of a core at 0.01 / c per second
([table](../../experiments/boundary-probe/README.md#the-verdicts-threshold-and-workload)).

The figures below come from the probe after a review on 2026-12-06 fixed
its timer ordering, matched the bodies of the call rows and added a
lookup baseline. Costs for the budget are means, the sustained cost;
medians are the typical latency
([results](../../experiments/boundary-probe/README.md#results-on-2026-12-06)).

- **Calls and the capability check fit on every request.** A call into
  another component in one address space costs 1.13–1.40 ns with a small
  body, about 0.2 ns over the inlined body; code placement alone moves
  call rows by 0.2–0.5 ns. The kind and rights tests cost 0.3–0.6 ns over
  the slot lookup alone, and the whole check adds +0.55 to +0.91 ns on
  average to a system call (+0.78 ns median). That holds for one slot
  that stays in the cache and a check that always succeeds. Both are
  under 0.2 % of the budget.
- **A system call needs batching at this rate.** The probe's minimal
  `syscall`/`sysret` round trip costs 20.7–21.6 ns in the guest, about
  2 % of the budget: cheap per request below about 460,000 requests per
  second per core, and at a million it needs about three requests per
  crossing. `int 0x80` costs 77 ns. Windows' null system call costs
  293 ns.
- **A round trip into another address space is a per-batch boundary.**
  Two switches through the kernel cost 41.7–42.3 ns within one space and
  182.9–215.6 ns between two spaces with PCID off, over seventeen VM
  boots: about 42 ns per CR3 load, plus refilling the touched
  translations. That is 18–22 % of the budget, so about nineteen to
  twenty-two requests per round trip at a million per second. The two
  spaces share their physical pages, so this is the cost for a small
  working set. Rows that switch address spaces vary between boots: in
  four of seventeen boots all of them were slower at once, by up to 1.4
  times
  ([across boots and builds](../../experiments/boundary-probe/README.md#across-boots-and-builds)).
  Windows spends 200 ns more per event round trip between two processes
  than within one.
- **A cross-core round trip is a per-batch boundary too.** Natively,
  with pinned threads, a request and reply over two cache lines, one
  written by each core, takes 84–92 ns to another core and 40 ns to the
  SMT sibling. At a million requests per second a waiting round trip
  needs about nine requests per crossing. A single line passed back and
  forth was not measured. *Inference:* a design that posts work to
  another core without waiting for each reply pays this as latency rather
  than CPU time.
- **No PCID on the workstation.** On bare metal on 2026-12-07 the CPU
  reported no PCID, as Linux confirmed, so every CR3 load drops the
  non-global translations. The bare-metal round trip into another
  address space took 163 ns (mean 160 ns), about 20–35 ns less than in
  the guest; calls, the system call and the CR3 load itself matched the
  guest. At the threshold it breaks even at about 62,000 crossings per
  second per core and stays a per-batch boundary
  ([bare-metal run](../../experiments/boundary-probe/README.md#bare-metal-run-on-2026-12-07)).

- **With the Zen 3 mitigations, nothing but calls fits on every
  request.** On 2026-12-07 the probe timed the mitigations R25 requires,
  in the guest. With safe RET and VERW (policy A) a system call costs
  42–59 ns (mean), against 21–31 ns for the same path unmitigated, so at
  a million requests per second its batch grows from three requests to
  five. With IBPB and its return fill at each switch, a round trip into
  another address space costs 666–709 ns, a batch of about seventy, or
  about 15,000 crossings per second per core. Policy B (IBPB on every
  entry) costs 230–270 ns per system call and, with the switch IBPB the
  plan asks for, 1,022–1,102 ns per round trip
  ([mitigation rows](../../experiments/boundary-probe/README.md#mitigation-rows-in-the-guest-2026-12-07-r25),
  [R25 verdict](../security/application.md#mitigation-verdict-guest)).
- **On bare metal, the TSA microcode makes a mitigated system call
  about four times dearer.** The bare-metal boot of the evening
  of 2026-12-07 loaded `0x0a201211`, the revision that closes TSA. Its
  VERW took about 145 ns instead of 2.5 ns, so a policy-A system call
  costs 189 ns, a batch of nineteen requests (five with policy A on the
  old microcode, three unmitigated), and a policy-A round trip into
  another address space 985 ns, a batch of ninety-nine (fifty-nine with
  policy A on the old microcode, seventeen unmitigated), or about 10,000
  crossings per second per core. On the firmware's older microcode, in
  the same boot, the same crossings cost 44 and 587 ns. One boot only
  ([bare-metal rows](../../experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25),
  [R25 verdict](../security/application.md#mitigation-verdict-bare-metal)).

**What the numbers are worth.** They are guest results: the probe ran
under WHPX, and Windows itself runs under Hyper-V with
virtualization-based security on. The morning's bare-metal boot of
2026-12-07 ran without mitigations; the evening's ran the mitigated rows
on both microcode revisions in one boot. Where a bare-metal figure
exists it replaces the guest's, which overstated the address-space round
trip. The cross-core result is the native one; in the VM the host places
the vCPUs.

**Verdict.** At the chosen threshold, in this guest, only calls and
capability checks are cheap enough to cross on every request at a
million requests per second per core. A system call into a minimal kernel
is cheap per request up to about half that rate. A round trip into
another address space or to another core is a per-batch boundary at any
rate above about 46,000–55,000 (address space) or 108,000–118,000 (core)
per second per core. The capability check is not where the cost of walls
lies. A minimal system call costs about 25 times the hot check, and a
round trip to another address space about 240 times; the check adds
about 4 % to the cheaper of the two.
*Inference:* for the
[two application paths](#option-d-two-application-paths), the probe
gives the wall side of the comparison. With the mitigations a hostile
domain needs on Zen 3 (policy A) and the TSA microcode, a walled app
pays about 189 ns per system call in a minimal kernel and about 985 ns
per round trip to a service in another address space, on bare metal in
one boot; without them it paid about 20 and 160 ns. The wall-less path
would replace these with calls of about 1 ns. Whether that saving
matters depends on how often the selected applications cross. The probe
alone therefore neither argues for nor against building the wall-less
path, but the mitigations make the saving per crossing about nine times
larger for system calls and about six times larger for round trips.
*Provisional, 2026-12-08:* the first
[crossing-rate measurements](../../experiments/crossing-rates/README.md)
counted two release builds of the same 152 packages and ordinary
desktop load. File events and CPU time (594 s) come from one build
(B1, 98 s, traced whole); system calls from the first 57.4 s of a second
build (B2, 94 s), the higher figure adding the machine's calls in B2's
remaining 36 s, background included. Priced at these costs, under
mappings of Windows file events to service round trips that are not yet
verified, these scenarios give the wall-less path a saving of
0.43–0.71 % of the build's CPU if only service requests became calls.
If system calls became calls too, 0.84–1.27 % with each file round trip
counted in addition to the system calls, or 0.76–1.13 % with each
replacing one; both ranges straddle the 1 % yardstick. The mitigations
alone cost 0.73–1.09 % or 0.65–0.97 % under the same two rules
([priced rows](../../experiments/crossing-rates/README.md#traced-builds-2026-12-08)).
Scenarios from two builds, not a measured range of one; lost events
unknown, CPU time not validated. *Superseded 2026-12-09:* a whole-build
trace of the same build with system calls
([results](../../experiments/crossing-rates/README.md#idle-baseline-and-whole-build-traces-2026-12-09),
0 lost events) counted 13.44 M system calls, only 0.5 M more than the
first 57.4 s above, so the higher figure, which added the machine's calls
for B2's tail, is withdrawn with every range built on it. Priced from
this one build, as a share of the build's CPU measured two ways (the
trace's 729.6 s, which covers all 538 processes, and the sampler's
588.2 s, which misses the short ones; the gap is not fully explained):
the saving with the kernel still walled is 0.35–0.72 %; in the kernel's
space 0.63–0.92 % with the trace's CPU time, all below the 1 %
yardstick, or 0.78–1.15 % with the sampler's, on either side of it; the
mitigations cost 0.54–0.99 %. Still under the unverified mapping of
Windows file events to round trips, one build of one project, and over
mismatched windows: the trace counts the build's processes up to the
trace's end, 60.6 s after the build's root ended, since one process has
no recorded end, while the sampler's CPU covers 90.6 s around the build;
whether any work fell after the root's end is not shown. The dumps
passed only a gross truncation check. An idle baseline on the same day,
at the trace level: about 29,000 system calls and 950 file requests per
second machine-wide, 4.6 and 16.9 times below the build's full-trace
averages. The game (Meridian) is not yet measured.
*Local measurement, 2026-12-11:* the same build traced with CPU samples
and stacks
([kernel-time split](../../experiments/kernel-time-split/README.md#results-2026-12-11),
one run) spent 17.6 % of its sampled CPU in the kernel, about 135 s. The
priced crossing model (13.44 M × 189.1 ns ≈ 2.5 s) is 1.9 % of that, so
most of the kernel time is the work behind the crossing, not the entry.
The filter manager (fltmgr.sys) is on 65 % of the build's kernel stacks,
about 11–12 % of all its CPU. The scanner's own filter is on 3.8 %, and
waits the scanner ended are 0.45 % of the measured thread time. A
comparison of model and sample, not a measured entry and return; wall
time not analysed.

## Open questions for the next steps

- **Workstation boundary probe:** On Tembrafo's Ryzen 7 5800X3D (rather than
  RedLeaf's 2014 Haswell, Asterinas's PCID-disabled single-core VM or
  Singularity's 2006 Athlon without tagged TLBs), what are the actual costs
  of a same-address-space call, a syscall round trip, an address-space
  switch with and without PCID, and a cross-core message? *Answered
  2026-12-06 in the guest and 2026-12-07 on bare metal:* see the
  [boundary probe verdict](#boundary-probe-r05-r06). The 5800X3D reports
  no PCID, so only the PCID-off switch exists on this machine.
- **Capability-layer properties (R06):** Can a small Rust model of
  capability derivation, revocation and untyped memory be property-tested,
  distinguishing allocation past the watermark from whole-region reset,
  against seL4-style integrity and authority confinement, and which
  invariants does the type system catch without tests? *Partly prepared
  2026-12-05:* a [safe-Rust capability model](../../experiments/capability-model/README.md#item-2-the-capability-model)
  passes eleven chosen scenarios, one per rule for derivation, revocation,
  retype from untyped memory, transfer and frame access. Each fails on a
  build that breaks its rule. The compiler enforces none of the eleven;
  private fields only stop callers from forging capabilities. A
  [second version](../../experiments/capability-model/README.md#item-3-devices-in-the-capability-model)
  adds devices. A device mapping is a capability under the frame
  capability it maps, so a frame's region resets only after its mappings
  are removed and invalidated. An outstanding command then holds its key
  and I/O address but not the frame. Eight device rules pass their chosen
  scenarios, and each fails on a build that breaks it alone. Again the
  compiler enforces none. *Answered 2026-12-06 for the model:* random
  operation sequences found no violation, and caught 26 of the 28 rule
  mutants tried and the `forged_completion` path; see the
  [property-test verdict](#capability-layer-property-test-r06-i06-i15).
- **Hardware memory tagging:** Apple states that its EMTE-based protection
  runs on A19 and M5 processors, while x86 ChkTag had no published
  specification or silicon on 2026-12-03. If ChkTag ships, could tagging
  protect a Rust kernel's unsafe core or hostile applications' heaps?
  [Tagging map entry](cheri.md#hardware-memory-tagging-map-entry)
- **Driver containment and recovery (I15, R08):** *Answered 2026-12-04*
  for the model and the published evidence; see
  [driver containment and recovery](#driver-containment-and-recovery-i15-r08).
  Still open: ATS, ACS, FLR and IOMMU groups on the workstation's devices,
  the cost of strict IOMMU invalidation, the I225-V's queue semantics, GPU
  engine reset, and driver-VM restart time.

## Open owner questions

Sent to the owner on 2026-12-03. Both are answered.

- **How much proof does the kernel core need?** *Answered 2026-12-03:* the
  owner chose the suggested option: safe Rust, a small audited unsafe core
  and randomized tests of seL4-style permission rules now, with proof of
  the permission-tracking part decided later.
  [Decision log](../../decision-log.md#2026-12-03---assure-the-kernel-core-with-safe-rust-and-tests-before-proof)
- **How do applications arrive?** As machine code built by their
  developers, which requires hardware isolation, or compiled by Tembrafo
  from a checked format, which would allow language isolation but exclude C
  and C++? Suggested: machine code with MMU isolation, and a checked format
  only for plug-ins or injected policies. *Correction, 2026-12-04:* as sent,
  the question overstated the constraint. A checked format need not exclude
  C and C++: Emscripten compiles both to WebAssembly. Singularity's
  exclusion came from its verifiable MSIL.
  *Owner's reply, 2026-12-03:* "Tembrafo apps: could we support both ideas?
  I like the idea of apps compiled locally, which will need no walls. But we
  probably need a compatibility mode, as it is unreasonable. This would
  allow us to get something going quicker. But still allow for max
  performance for selected apps." Evaluated below as option D. *Answered
  2026-12-03:* the owner approved the staged option D.
  [Decision log](../../decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)

### Option D: two application paths

The owner proposed two paths. Ordinary machine code runs behind hardware
walls, and a checked format that Tembrafo compiles locally runs without
walls for selected apps.

**Settled** ([decision log](../../decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)):

- Every application can run behind hardware walls, and that path is built
  first.
- The interface to the OS is the same on both paths.
- If the wall-less path is built, the owner selects which apps use it.

**Still open:**

*Since 2026-12-06* the wall-less path is a research priority, as part of
the owner's goal of maximum performance for selected apps
([working assumption](../../decision-log.md#2026-12-06---maximum-performance-for-selected-apps-is-a-research-priority)).
Whether to build it is still decided after the boundary probe and R25.

- Whether to build the wall-less path.
- Its checked format and verifier.
- Where its apps run.
- Its confidentiality, after R25. *Since 2026-12-06:* if R25 finds no
  mitigation whose cost the owner accepts, speculative leaks among
  wall-less apps are an accepted, documented weakness. Leaks of the
  kernel's or walled apps' secrets are not accepted
  ([decision](../../decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness)). *Since
  2026-12-07:* R25 found no such mitigation on Zen 3
  ([verdict](../security/application.md#wall-less-apps-no-published-confidentiality-on-zen-3)).

The evaluation below informed the decision.

- **Feasible on x86-64, and Singularity designed for the mix.** Its
  protection domains each hold one or more SIPs, in "configurations ranging
  from pure SIP to pure HIP". The mapping of SIPs to domains "is determined
  by system policy configuration and can be changed by an administrator".
  It kept hardware isolation "as a defense-in-depth against potential
  failures in software isolation mechanisms". Singularity did not build
  option D's compatibility path. "All untrusted code that runs in a SIP must
  be verifiably safe", and running unsafe code in its own domain was
  proposed but not explored.
  [Protection domains](singularity.md#where-each-guarantee-comes-from) ·
  [Unsafe code](singularity.md#trusted-base-and-what-it-leaves-open)
- **Price: the local compiler or its checker becomes the wall.** Every
  wall-less app relies on the same compiler or checker, so one bug opens all
  of them at once. Cranelift's CVE-2023-26489 and the `cve-rs` exploit of a
  rustc soundness bug show that both a sandboxing compiler and safe Rust
  source have failed this way.
  [Limits of language isolation](research.md#limits-of-language-isolation-against-hostile-code)
  *Inference:* how far a bug reaches depends on where wall-less apps run:
  - In the kernel's address space, as in Singularity's fastest
    configuration, the bug reaches the kernel and so everything.
  - In a separate shared user-mode address space, it reaches the other
    wall-less apps and the authority they hold. Walled apps and the kernel
    stay protected by hardware.
  Checking the compiler's output with a small checker, as Singularity
  planned and Verve did, shrinks the trusted part without removing it.
- **Confidentiality in a shared address space is unestablished.** V8's
  authors concluded in 2019 that speculative execution defeats
  language-enforced confidentiality within one address space. Swivel
  (2021) later hardened WebAssembly against Spectre under an explicit model
  that assumes a correct compiler and runtime and, for all but one variant,
  disabled SMT, and excludes memory-subsystem attacks. Its deterministic software variant
  cost 3.3–86.1% on SPEC CPU2006.
  [Limits of language isolation](research.md#limits-of-language-isolation-against-hostile-code)
  *Inference:* whether wall-less apps can keep secrets from each other, and
  in the kernel's address space from the kernel, depends on the runtime,
  CPU and cost Tembrafo would accept. R25 carries that question. Until it
  answers, the wall-less path suits only apps the owner trusts not to spy on
  their neighbors.
  *Since 2026-12-07:* R25 found no published mitigation set that makes
  them confidential on Zen 3, and states the weakness as a conservative
  policy ([R25 verdict](../security/application.md#wall-less-apps-no-published-confidentiality-on-zen-3)).
- **Decide now:**
  - Every app can run behind hardware walls, and this path comes first.
  - The application interface (capabilities and channels) is the same on
    both paths, so a wall-less path can be added later without changing
    apps.
- **Decide later:**
  - Whether to build the wall-less path at all. That waits for the
    boundary probe to measure wall cost on the workstation. Singularity's
    25.1–29.6% (against paged SIPs) came from a 2006 CPU without tagged
    TLBs.
  - The checked format and its verifier, evaluated per format for source
    compatibility and guarantees.
  - Whether wall-less apps share the kernel's address space or their own.
  - The confidentiality question, after R25.

  The owner selects the apps; the decision already settles that.

Recommendation: accept option D in this staged form. Record the hardware
path and the shared interface as the decision, and keep the wall-less path
as a candidate here. *Approved by the owner on 2026-12-03;* the wall-less
path remains a candidate.
[Decision log](../../decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)
