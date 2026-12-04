# Isolation candidates for Tembrafo

These candidates apply the isolation findings to Tembrafo's working
assumptions: an
[interactive workstation](../../decision-log.md#2026-11-30---target-an-interactive-workstation)
with [hostile applications and faulty drivers](../../decision-log.md#2026-11-30---threat-model-hostile-applications-faulty-drivers)
and [native programs first](../../decision-log.md#2026-11-30---native-programs-first-foreign-binaries-deferred).
The findings are the [Rust systems R07, R08 and R10](research.md) and the
earlier foundations [Singularity (R05)](singularity.md), [seL4 (R06)](sel4.md)
and [CHERI (R09)](cheri.md). Two outcomes are settled owner decisions:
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

## Open questions for the next steps

- **Workstation boundary probe:** On Tembrafo's Ryzen 7 5800X3D (rather than
  RedLeaf's 2014 Haswell, Asterinas's PCID-disabled single-core VM or
  Singularity's 2006 Athlon without tagged TLBs), what are the actual costs
  of a same-address-space call, a syscall round trip, an address-space
  switch with and without PCID, and a cross-core message?
- **Capability-layer properties (R06):** Can a small Rust model of
  capability derivation, revocation and untyped memory be property-tested,
  distinguishing allocation past the watermark from whole-region reset,
  against seL4-style integrity and authority confinement, and which
  invariants does the type system catch without tests?
- **Hardware memory tagging:** Apple states that its EMTE-based protection
  runs on A19 and M5 processors, while x86 ChkTag had no published
  specification or silicon on 2026-12-03. If ChkTag ships, could tagging
  protect a Rust kernel's unsafe core or hostile applications' heaps?
  [Tagging map entry](cheri.md#hardware-memory-tagging-map-entry)
- **Driver containment and recovery (I15, R08):** How does extending
  [experiments/revocation/model.rs](../../experiments/revocation/model.rs) to
  close `drop_in_flight` and `wrong_region` map onto PCIe Function Level
  Reset (FLR), IOMMU IOTLB invalidation latency, and driver-VM recovery for
  the workstation's NVMe, NIC and RTX 3070 Ti? R05, R06 and R09 add two
  candidate fixes to test: children-before-reclamation and per-submission
  completion matching. For each device, ask separately when the old frame
  may be released and when a queue or I/O address may be reused.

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

- Whether to build the wall-less path.
- Its checked format and verifier.
- Where its apps run.
- Its confidentiality, after R25.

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
