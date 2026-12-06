# Research handoff

Start with the next step below when continuing the project. If the owner
names a topic, follow that topic in the [research backlog](research-backlog.md).
The [research workflow](research-workflow.md) explains where findings,
candidates, measurements, and decisions belong.

## Working method

The owner works incrementally. An AI agent does most of the research and the
owner reads the results. Plan one step at a time. When a step finishes, the
agent evaluates how to continue and the owner chooses the next step.

## Where things stand

The [decision log](decision-log.md) records the workstation scenario,
threat model and compatibility scope. See the [lab inventory](environment.md)
before interpreting guest results as physical-device measurements.

The [cache replay](experiments/cache-replay/README.md), [Rust revocation
model](experiments/revocation/README.md) and [Vulkan dispatch
probe](experiments/vulkan-dispatch/README.md) have run. The replay isolates
an admission-policy difference that appears only at a budget that just fits
the index. The Rust compiler catches two CPU-side mistakes. It accepts
dropping a buffer or misdelivering a completion while a device request is
outstanding. The probe ran one compute shader on the stock Windows driver.

The GPU investigation (R23–R24, I02, I15) identified an RTX 3070 Ti on the
development PC and compared ways to drive it. The GPU placement candidate
below tests placement on its stock Vulkan driver.
[Driver options](research/gpu/research.md#what-a-geforce-driver-needs-from-the-os)

On 2026-12-03 the handoff put isolation ahead of the policy experiments. The
first isolation session covered Theseus (R07), RedLeaf (R08), Asterinas
(R10) and Linux `rust_binder` CVEs from primary papers, CNA records and
pinned source revisions, and updated the synthesis and revocation candidates.
[Isolation findings](research/isolation/research.md) ·
[Isolation candidates](research/isolation/application.md)

The second isolation session, also on 2026-12-03, covered Singularity (R05),
seL4 (R06) and CHERI (R09), with a short map entry on hardware memory
tagging. None of the six systems makes DMA safe. seL4 verifies only C-level
functional correctness on x86-64 and supports neither the AMD IOMMU nor
AMD-V. Singularity's language isolation depended on every program arriving
as verifiable bytecode; for Tembrafo, such isolation would rest on a checked
format's verifier, not on where compilation runs. CHERI's revocation must
cancel or wait for asynchronous I/O and cannot reach devices. The scoped
verdict keeps the MMU for hostile applications and adds two candidate fixes to the revocation
model. The owner accepted safe Rust and tested permission rules before
proof for the kernel core, and two application paths: hardware walls first
for every app, with a locally compiled, wall-less path for selected apps
decided after the boundary probe and R25.
[Option D](research/isolation/application.md#option-d-two-application-paths)
[Singularity](research/isolation/singularity.md) ·
[seL4](research/isolation/sel4.md) · [CHERI](research/isolation/cheri.md) ·
[What R05, R06 and R09 change](research/isolation/application.md#what-r05-r06-and-r09-change) ·
[Owner questions](research/isolation/application.md#open-owner-questions)

On 2026-12-04 the owner confirmed the driver containment step (I15, R08).
A new [containment model](experiments/revocation/README.md#containment-extension-i15-r08)
tested both candidate fixes. In the model they close `drop_in_flight` and
`wrong_region` once only an IOMMU invalidation releases a frame. Completions
and resets then govern only the reuse of keys, queues and I/O addresses.
The AMD IOMMU specification makes frame release independent of the device
while ATS is off. Reuse needs device evidence, which public sources give
only for the NVMe SSD, and replay there only for retry-safe commands. The
I225-V and the RTX 3070 Ti stay unresolved under native ownership and in a
driver VM alike. An adapter-wide GPU reset loses every client's device, and
narrower GPU failures are unresolved. The remaining risk is a failed driver
that reports an unfinished command as complete. The owner's review of the
same day bounded these results and found six gaps in the model.
[Containment verdict](research/isolation/application.md#driver-containment-and-recovery-i15-r08) ·
[Device evidence](research/isolation/device-recovery.md) ·
[PCI topology](environment.md#pci-topology-and-dma-isolation)

Later on 2026-12-04 the capability-layer step closed those six gaps, its
first work item, in a copy of the runtime. Each gap's test failed on the
unfixed copy and passes on the fixed one. Five failed at run time and the
payload test failed to compile. Submission queues now share completion rings
that only the runtime reads, and no caller supplies an epoch. A deleted
queue's keys wait until its ring drains, and a controller reset retires
every queue. Unknown queues are refused, handles are bound to their runtime,
and teardown unmaps before it frees. A region maps at most one frame, and
lost writes return their bytes for replay. `forged_completion` stays open.
[Item 1 results](experiments/capability-model/README.md#item-1-closing-the-containment-gaps)

A review on 2026-12-05 raised seven findings on that work. All held and
were fixed, each shown failing first. The runtime now owns every frame's
bytes, so a caller cannot free a mapped buffer. Every result names its
queue and command identifier. Ring numbers are names, so no topology
overflows. Re-creating a live queue is refused. The teardown-order and
wrong-ring tests now fail on mutants that the old tests let through.
[Review results](experiments/capability-model/README.md#review-of-2026-12-05)

Later on 2026-12-05, item 2 built the capability model on its own, in
`capabilities.rs`. Eleven rules govern derivation, revocation, retype and
transfer. They follow the seL4 17.0.0 source, with frame rights from its
x86 code, except rule 9's receiver check and rule 11's frame bounds, which
are the model's own. While a region has children, allocation goes past its
watermark. Once none remain, a reset zeroes the region. Each rule's test
failed first on a version without the rules. A build that undoes that rule
alone fails it again. All such builds compiled, so the compiler enforces
none of the rules. Unlike seL4, the model makes every copy a child of its
source, so revoking a copy also deletes the copies made from it.
[Item 2 results](experiments/capability-model/README.md#item-2-the-capability-model)

A review of item 2 on 2026-12-05 raised seven findings. All held and were
fixed, each shown failing first. A frame capability without Read can no
longer write, as on x86. A transfer keeps the sent capability's rights, so
a sender narrows them by deriving a copy first. The README states that the
harness supplies the acting subject and the model trusts it. New tests
cover a copy's inherited watermark, the revocation of a plain copy, and
both endpoint-rights checks; the four mutants that the old tests let
through now fail. The isolation topic note links the results.
[Review of item 2](experiments/capability-model/README.md#review-of-item-2-2026-12-05)

Later on 2026-12-05 the owner confirmed item 3, which folded the fixed
runtime into a copy of the capability model, `devices.rs`. A device
mapping is now a capability under the frame capability it maps, so a
frame's region resets only after its mappings are removed and invalidated.
A copy of a mapping is unmapped, and a mapping grants the device only the
frame capability's rights, as in seL4's x86 code. An outstanding command
holds its key and I/O address but not its frame. The runtime's rules on
devices, completions, ring epochs and lost writes carry over. Each of the
eight new rules' tests failed first on a version without the rules. Each
of eleven builds that undoes one rule, or one part of a rule, fails that
rule's test and no other. All compiled, so the compiler enforces none of
the rules. `forged_completion` stays open.
[Item 3 results](experiments/capability-model/README.md#item-3-devices-in-the-capability-model)

A review of item 3 on 2026-12-06 raised eight findings. All held. None
changed a rule, so the model behaves as before; the fixes are in the
README and the tests. A mapping is removed by deleting it or by revoking a
capability above it, not by revoking itself. In seL4, revoking a plain
copy reaches nothing. Write-only DMA, which seL4 allows, is outside the
model, and shutdown with a device that outlives the model is not
modelled. A replay matches what the device read only if the frame stayed
unchanged. Five new mutants passed the old tests and fail the
strengthened ones, each in its own rule's test alone. They cover the copy
a mapping hangs under, an address released between two retirements,
draining an unrelated ring, the reset's reach across rings, and the whole
payload. The README's build recipe now enforces the 5,000 MB check.
[Review of item 3](experiments/capability-model/README.md#review-of-item-3-2026-12-06)

## Next step

**Capability-layer property test with device children (R06, I06, I15).**
*Confirmed by the owner on 2026-12-04, relayed by the Project orchestration
session, over the boundary probe in QEMU. The owner starts it in a new
session.* It implements the owner's
[decision on kernel-core assurance](decision-log.md#2026-12-03---assure-the-kernel-core-with-safe-rust-and-tests-before-proof).

Question: do seL4-style integrity and authority confinement hold in a small
Rust model of capability derivation, revocation, untyped memory and device
mappings? Do the containment rules hold too, under random operation
sequences rather than five chosen scenarios?

*Status: item 1 below was done on 2026-12-04
([results](experiments/capability-model/README.md#item-1-closing-the-containment-gaps))
and revised after the review of 2026-12-05
([review](experiments/capability-model/README.md#review-of-2026-12-05)).
Item 2 was done on 2026-12-05
([results](experiments/capability-model/README.md#item-2-the-capability-model))
and revised after the owner's review that day
([review](experiments/capability-model/README.md#review-of-item-2-2026-12-05)).
Item 3 was done later that day, on the owner's word
([results](experiments/capability-model/README.md#item-3-devices-in-the-capability-model)),
and revised after the owner's review of 2026-12-06
([review](experiments/capability-model/README.md#review-of-item-3-2026-12-06)).
Item 4 follows only on the owner's word. It builds on `experiments/capability-model/devices.rs`;
`capabilities.rs` and `containment.rs` stay as recorded.*

### What is settled

- **Owner decisions that bind the step.** The kernel core is safe Rust
  around a small audited `unsafe` core. Randomized grant/revoke tests check
  integrity and authority confinement as properties, not as theorems. The
  decision chooses no proof tool and leaves DMA to IOMMU ownership. The
  [threat model](decision-log.md#2026-11-30---threat-model-hostile-applications-faulty-drivers)
  covers hostile applications and faulty drivers and trusts device
  firmware.
- **seL4 semantics to model** (findings, not decisions). `Mint` silently
  downgrades rights above the source's, and a badge cannot change once set.
  `Revoke` deletes every derived child. An untyped region allocates at a
  watermark while children exist, and resets and zeroes only when none
  remain. Authority confinement assumes a well-formed policy, with no Grant
  between separate labels.
- **Containment rules to fold in** (results of 2026-12-04, as bounded by
  the owner's review the same day). Only an IOMMU invalidation releases a
  frame: clear the entry, invalidate, then wait for `COMPLETION_WAIT`, with
  ATS off (AMD §2.4.1). Completions and resets govern only the reuse of
  keys, queues and I/O addresses. A completion must match its reported key,
  the generation bits in its CID and the current epoch of its completion
  ring. A key is reusable only once no older completion carrying it can
  arrive. A deleted submission queue's keys become reusable only once its
  completion ring is drained or replaced. An I/O address that an outstanding
  command names stays quarantined. Private fields stop a client from
  freeing a buffer or building a handle. They do not stop it from
  presenting a handle that another runtime issued. The open risk is a
  failed driver that reports an unfinished command as complete
  (`forged_completion`). Trusted code must read completions from a ring the
  driver cannot write. Otherwise the driver's addresses stay quarantined
  from submission until trusted reset evidence.

### What the step should produce

1. *Done on 2026-12-04.* First, close the six gaps the review found in the
   [containment runtime](experiments/revocation/containment.rs)
   ([limits](experiments/revocation/README.md#containment-extension-i15-r08)),
   before anything else is built on it. Work on a copy, so that the
   revocation experiment's recorded results stay reproducible. Give each gap
   its own test, and show that the test fails on the unfixed copy before
   making the fix. *The Project orchestration session set this order on
   2026-12-04; the owner can overturn it.*
   - separate submission queues from a completion ring they may share. The
     ring's epoch changes only when it is drained or replaced, and a
     controller reset retires every queue;
   - refuse unknown queue numbers instead of panicking;
   - bind handles to the runtime that issued them;
   - end each run with a checked teardown that unmaps before any buffer is
     freed;
   - enforce one frame per region, or reserve and quarantine whole ranges;
   - keep the payload of outstanding writes, so that retry-safe commands
     can be replayed.
2. *Done on 2026-12-05, revised after the owner's review that day.* Model
   capabilities: derive, revoke and retype from untyped memory. Distinguish allocation past the watermark from
   whole-region reset, as seL4 17.0.0 does.
3. *Done on 2026-12-05, in
   [`devices.rs`](experiments/capability-model/README.md#item-3-devices-in-the-capability-model),
   revised after the owner's review of 2026-12-06.* Fold the
   [fixed runtime](experiments/capability-model/containment.rs)
   into [that model](experiments/capability-model/capabilities.rs):
   device mappings and outstanding commands as children, frame release
   only after mapping removal, key and I/O address reuse, ring epochs. In
   the fixed runtime the device posts completions with
   `post` and only the runtime reads them with `reap`. `delete_queue` and
   `controller_reset` stand for reset evidence and return the commands they
   retire, with each write's bytes. Every result names its queue and command
   identifier. The runtime owns each frame's bytes, and its per-thread trace
   records unmaps and frees in order. Ring numbers are names.
4. Generate random operation sequences with a small built-in generator and
   a printed seed, so that `rustc` alone builds the test, with no crates and
   no `unsafe`. Include tag reuse past the 16-step generation wrap across
   two regions. Check integrity, authority confinement, no frame reclaimed
   while mapped, no I/O address reused while a command names it, and at
   most one command retired per completion. Check them against an
   independent record of the work submitted to and actually finished by the
   simulated device, not against the runtime's own table.
5. Show that the test can fail. At least one `--cfg` build that breaks a
   rule, such as a revoke that skips a child or the `forged_completion`
   path, must make the random test report a violation and its seed. The
   `forged_completion` variant must fail even with one outstanding command.
6. Record which invariants the type system enforces, which need runtime
   checks, and which the random test broke.

The owner set no threshold. Choose the number of sequences, their length
and the seeds before the run, and record them.

Deliverables:

- `experiments/capability-model/` (proposed name) with the source and a
  README giving the question, backlog IDs, hardware, software, command,
  dated results and limits.
- A verdict section in the
  [isolation candidates](research/isolation/application.md) that answers the
  capability-layer entry under
  [open questions](research/isolation/application.md#open-questions-for-the-next-steps).
- Result links in the R06, I06 and I15 backlog rows, a synthesis update only
  if the verdict changes it, and a refreshed handoff as described in
  [passing the work on](#passing-the-work-on). No decision-log entry unless
  the owner accepts a new commitment.

Verdict: state which invariants the type system enforces, which need runtime
checks or tests, and whether the model justifies weighing selective proof.

### Reading order

1. This section and [where things stand](#where-things-stand).
2. The decision-log entries on
   [kernel-core assurance](decision-log.md#2026-12-03---assure-the-kernel-core-with-safe-rust-and-tests-before-proof)
   and the
   [threat model](decision-log.md#2026-11-30---threat-model-hostile-applications-faulty-drivers).
3. [What the seL4 proofs establish](research/isolation/sel4.md#what-the-proofs-establish)
   and [seL4 capabilities](research/isolation/sel4.md#capabilities-delegation-revocation-and-reuse).
4. [What R05, R06 and R09 change](research/isolation/application.md#what-r05-r06-and-r09-change)
   and the
   [containment verdict](research/isolation/application.md#driver-containment-and-recovery-i15-r08).
5. The [item 3 results](experiments/capability-model/README.md#item-3-devices-in-the-capability-model)
   with its [review](experiments/capability-model/README.md#review-of-item-3-2026-12-06),
   and `experiments/capability-model/devices.rs` with the files it
   includes: `devices_caps.rs` (the model), `devices_rules.rs` (item 2's
   tests) and `devices_device_rules.rs` (the device tests), 1,591 lines
   before the move-only split of 2026-12-06. Item 4 builds on those
   files. Then the
   [item 2 results](experiments/capability-model/README.md#item-2-the-capability-model)
   with its [review](experiments/capability-model/README.md#review-of-item-2-2026-12-05),
   and `experiments/capability-model/capabilities.rs` (822 lines, 291 of
   them tests). Then the
   [item 1 results](experiments/capability-model/README.md#item-1-closing-the-containment-gaps)
   and the fixed `experiments/capability-model/containment.rs` (790 lines,
   192 of them tests). The
   [containment extension](experiments/revocation/README.md#containment-extension-i15-r08)
   explains the rules it inherits. `model.rs` there is the earlier
   single-owner model.
6. Only when a device rule needs its source: the
   [device recovery findings](research/isolation/device-recovery.md) and the
   AMD specification below.

### Host rules

The owner runs this repository's sessions on a shared host with little free
memory, coordinated by the Project orchestration session.

- **Builds.** Single-file `rustc` builds only, never cargo, one at a time.
  Each build must refuse to start below 5,000 MB of free memory. Since
  2026-12-05 they need no "want compiler" handshake. Heavier work needs
  that session's go. Other worktrees compile on the same host, so free
  memory often dips below the limit; wait for it to recover.
- **AMD IOMMU specification.** The owner's copy of rev. 3.05 is at
  `%USERPROFILE%\Downloads\48882-3.05.pdf`, because AMD's site refuses
  automated downloads. The owner permitted reading that one file in place.
  Never copy it into the repository. Cite
  [AMD's URL](research/isolation/device-recovery.md#sources) with revision,
  section and printed page.
- **Asking first.** Ask the orchestration session before starting a VM or a
  Codex round. Questions for the owner go through it in plain language, one
  at a time.
- **Commits.** Commit only on the owner's direct word.

## Candidates for later steps

Ordered by the 2026-12-04 evaluation. Each evaluation may reorder,
merge or drop them. Experiment candidates end with a proposed verdict. Before
the run, the owner confirms it and sets any threshold, as in the
[local-inference conditions](research/local-inference/application.md#three-conclusions-to-reach).

- **Boot a probe and measure isolation boundaries (R05, R06).** Boot a
  minimal Rust kernel in QEMU on the workstation with UEFI, serial output,
  paging and one interrupt. First check that QEMU runs with the Windows
  Hypervisor Platform, as the [lab inventory](environment.md) requires.
  Measure a call into another component in the same address space, a system
  call round trip, an address-space switch with and without PCID, and a
  message between two cores through shared memory—replacing RedLeaf's 2014
  Haswell, Asterinas's PCID-disabled single-core VM and Singularity's 2006
  Athlon baselines with local Ryzen 7 5800X3D numbers. Cross-check guest
  timings against native measurements. Keep the probe small and move it to
  the OS repository if it grows into a kernel. Verdict: state which boundaries are cheap enough to
  cross on every request and which only per batch. The result also feeds
  the owner's
  [decision on a wall-less application path](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first).
- **Observe device capabilities under Linux (I15).** The owner boots a
  Linux live system on the workstation, without installing it, and records
  `lspci -vvv` and `/sys/kernel/iommu_groups`. Verdict: state which devices
  offer FLR and ATS. Also state whether the I225-V must share an ownership
  unit with the chipset's USB and SATA controllers. The result settles the
  open capability rows of the
  [containment verdict](research/isolation/application.md#driver-containment-and-recovery-i15-r08).
- **Security against hostile applications (R25–R32, I17–I19).** Verify the
  leads and write `research/security/research.md`. Go deep only on the five
  angles inside the threat model, and frame the threat-model question for the
  synthesis.
  [Scope, questions and leads](research/security/application.md)
- **Barrelfish (R03).** Start with the original multikernel paper linked in
  the seed. Identify an operation the authors measured, the shared-state
  baseline, and the topology on which the result depended. Capture the
  evidence and limits in `research/barrelfish/research.md`. In
  `application.md` frame one question about coordinating resource allocation
  on the project's PC. Record the core-complex and cache topology of each
  machine first, since the result depended on topology.
  [Barrelfish lead](research-backlog.md#research-leads) ·
  [Existing allocator question](research/exokernel/application.md#open-questions)
- **Extend the cache replay (R01, I01).** Give the manager the option to
  bypass admission on the existing one-pass bit. Compare identical actions
  before adding hints. Test releasing a one-pass page after a hit separately
  from bypassing admission on a miss. Capture a build with semantic hints
  available at access time. Vary the budget for every workload, since the
  synthetic scan separates the policies only at four slots. Report foreground
  and background progress separately. The current real ZIP trace supplies a
  baseline without semantic annotations. Verdict: if bypass in the manager
  matches explicit control across budgets on the captured build, favor hints
  for this interface. A reproducible gap at the same budget and knowledge
  justifies more control.
  [Comparison rule](synthesis.md#application-specific-policy-and-system-wide-resource-control)
- **Time the misses on a shared device (R01).** Use the cache replay
  extension to select an informative workload for a timed run. Record device,
  software, cache conditions, and repetitions. Compare throughput and tail
  latency for each client. Cao's competing readers had similar I/O counts but
  different elapsed times, so trace counts alone leave the effect on the
  neighbor open. Record what the timed results change in the
  [policy comparison](synthesis.md#application-specific-policy-and-system-wide-resource-control).
  Verdict: if the neighbor's tail latency changes by more than the owner's
  threshold while its miss count stays the same, memory budgets alone do not
  isolate clients and device arbitration joins the comparison.
  [Competing-reader measurements](research/exokernel/research.md#related-research-on-caching-and-reclamation)
- **GPU placement experiment (I02, R23, R24).** Follow the
  [placement experiment](research/gpu/application.md#first-experiment) on the
  stock Windows driver. Build the renderer harness so that the local-inference
  experiment can reuse it. Verdict: a calibrated placement rule that beats
  both fixed policies on the held-out sequence supports a task model with
  placement. If placement pushes the renderer's frame time past the owner's
  threshold under every admission limit tried, system-wide GPU scheduling
  becomes a precondition.
- **Local inference (R33–R37, I20), after the security research.** Decide
  whether the OS gains anything from understanding local models. Reach the
  three conclusions on GPU arbitration, the value of a shared service, and
  whether that service needs new OS mechanisms. Running it after the security
  research lets it link those findings instead of repeating them. Its
  proposed experiment waits for the GPU placement renderer harness.
  [Scope, conditions and leads](research/local-inference/application.md)

## Parked

- **SSD segment-cleaning replay (R20–R22, I16).** Designed and
  self-contained, but outside the isolation and device-ownership questions
  the synthesis prioritizes. Run it when the owner names storage. Replay a
  build workload to see whether grouping files that will be deleted together
  reduces copying during cleaning.
  [Storage experiment](research/ssd-storage/application.md#first-experiment)

## Passing the work on

When a step finishes, link the result from the relevant backlog entry. Keep
the measurements in the experiment or topic note. Then:

1. Give the owner a short reading guide: what was found, which notes to read
   in what order, and what remains uncertain.
2. Evaluate how to continue. Compare two or three candidates, recommend one
   and say what it would answer.
3. Write the recommendation into the next step as one concrete question a
   session can answer. Mark it proposed until the owner confirms it, and
   update the candidates.
