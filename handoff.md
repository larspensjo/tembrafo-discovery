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

On 2026-12-06 items 4 to 6 finished the capability-layer step. A harness,
`properties.rs`, drives item 3's model with seeded random operation
sequences. It checks every step against its own record of capabilities,
memory and the simulated device's work. 4 million steps in two
configurations found no violation of integrity, authority confinement,
frame reclamation, address reuse or completion matching. The test caught
26 of the 28 builds tried that each undo one rule; nine of item 2's
mutants were not ported. It also caught
`forged_completion` with only one command outstanding. The two builds it
missed remove the ring and generation checks. Those guard only against a
faulty device or a driver that writes the ring, which an honest device
never produces. Over 1,500 identifiers were reused past the 4-bit
generation wrap, and none retired the wrong command. The compiler
enforces none of the 19 rules. In 58 cases a lost write's bytes reached a
subject without Read to its frame, a confidentiality gap that item 3's
limits had predicted. The verdict: the model does not yet justify weighing
selective proof, but it names the target, the region-reset invariant. A
review the same day made the harness's checks stricter: an address stays
held until the kernel reads the completion, every step compares the count
of outstanding commands, each new CID and each new object's base are
predicted from the record, and coverage requires disjoint regions. No
violation appeared, and six more mutants were added.
[Review of items 4 to 6](experiments/capability-model/README.md#review-of-items-4-to-6-2026-12-06)
[Items 4 to 6](experiments/capability-model/README.md#item-4-random-operation-sequences) ·
[Verdict](research/isolation/application.md#capability-layer-property-test-r06-i06-i15)

Later on 2026-12-06 the owner made maximum performance for selected apps a
research priority. It is measured on games and 3D rendering, local AI
inference, and builds and compiles, and pursued through the wall-less path
and other mechanisms such as better memory allocation. The decision of
2026-12-03 still stands: walls come first for every app, and the build
decision on the wall-less path waits for the boundary probe and R25. The
candidates below were reordered to match. The owner also accepted
Spectre-type leaks among wall-less apps as a documented weakness, unless
R25 finds a mitigation whose cost he accepts. That acceptance does not
cover the kernel's or walled apps' secrets.
[Working assumption](decision-log.md#2026-12-06---maximum-performance-for-selected-apps-is-a-research-priority) ·
[Accepted weakness](decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness)

## Next step

**Boot a probe and measure isolation boundaries (R05, R06).** *Proposed
on 2026-12-06 by the session that finished the capability-layer step. The
owner confirms it or picks another candidate. Starting a VM needs the
Project orchestration session's go.*

Question: on the workstation's Ryzen 7 5800X3D, what does each of these
cost? A call into another component in the same address space, a system
call round trip, an address-space switch with and without PCID, and a
message between two cores through shared memory. Which of them can be
crossed on every request, and which only once per batch? And what does
one capability lookup and rights check add to the same system call?

### Why this step (evaluation of 2026-12-06)

On 2026-12-06 the owner made maximum performance for selected apps a
research priority. The kinds of app are games and 3D rendering, local AI
inference, and builds and compiles. The means include the wall-less path
and better memory allocation
([working assumption](decision-log.md#2026-12-06---maximum-performance-for-selected-apps-is-a-research-priority)).
That makes the probe more urgent, not less: it measures what crossing a
wall costs, which is what the wall-less path would save, and with R25 it
decides whether to build that path.

Three candidates were compared before the owner set that priority:

1. **The boundary probe.** The owner's
   [decision on two application paths](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)
   waits for it. It replaces three baselines that the isolation research
   could only quote: RedLeaf's 2014 Haswell, Asterinas's PCID-disabled
   single-core VM and Singularity's 2006 Athlon
   ([baselines](research/isolation/research.md#comparison-of-the-rust-systems)).
   With one paired measurement it also tells what a capability check
   costs per request. The property test showed that the compiler
   enforces none of the 19 rules, so each is a run-time check. That says
   nothing about how many instructions an optimizer leaves on a given
   call path. Only a measurement of that path shows the cost.
2. **Device capabilities under Linux (I15).** This step is cheap and
   needs only the owner's time to boot a live system. It settles the
   FLR, ATS and IOMMU-group rows of the
   [containment verdict](research/isolation/application.md#driver-containment-and-recovery-i15-r08),
   but those rows decide only which devices can be recovered. They do not
   affect the two-paths decision. It can run beside the probe.
3. **Capability-layer follow-ups.** These close the lost-payload gap and
   add a faulty-device mode so that the random test covers the ring and
   generation checks. Each is small, but none answers a new question. The
   move-only split of `properties_harness.rs` was done on 2026-12-06.

Recommendation: the boundary probe, with the Linux observation alongside
if the owner has time.

### What is settled

- **Owner decisions.** Hardware walls first for every application, and the
  wall-less path waits for this probe and for R25
  ([decision](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)).
  Research stays in this repository; if the probe grows into a kernel, it
  moves to the OS repository.
- **Lab.** QEMU on Windows can use WHPX only with the Windows Hypervisor
  Platform feature enabled. QEMU was absent from PATH at the inventory
  ([lab inventory](environment.md)).
- **What the capability step leaves for this one.** In the model, every
  authority and containment rule is a run-time check
  ([verdict](research/isolation/application.md#capability-layer-property-test-r06-i06-i15)).
  Their cost per request is part of the boundary cost, and it needs its
  own paired measurement (step 3 below).

### What the step should produce

1. Check that QEMU runs with WHPX on the workstation, and record the
   versions and features in the [lab inventory](environment.md). Ask the
   orchestration session before starting a VM.
2. A minimal Rust kernel in QEMU with UEFI boot, serial output, paging
   and one interrupt. *Proposal:* build it with `rustc` alone for the
   `x86_64-unknown-uefi` target, so that no cargo build is needed. Cargo
   would need the orchestration session's go. The probe needs `unsafe`
   for page tables, the TSC and the interrupt; keep it in one marked
   place.
3. The four measurements, with the number of repetitions, medians and
   tails, the TSC frequency, and PCID on and off. Cross-check the guest
   timings against native measurements on the same machine. Add a fifth,
   paired measurement: the same system call with and without a
   capability lookup and rights check like the model's (index a slot,
   compare the object kind, mask the rights), alternated within one run.
   Report the difference per request and set it against a request rate
   and a per-request budget for a named workload, agreed with the owner
   before the run.
4. `experiments/boundary-probe/` with the source and a README giving the
   question, backlog IDs, hardware, software, command, dated results and
   limits.
5. Verdict: which boundaries are cheap enough to cross on every request,
   and which only once per batch, and whether a capability check fits
   the per-request budget. Without the paired measurement, limit the
   verdict to the measured boundary costs. Add it to the
   [isolation candidates](research/isolation/application.md), and link
   it from the R05 and R06 backlog rows. Ask the owner whether it changes
   the two-paths decision; do not add a decision-log entry unless the
   owner accepts one.

The owner set no threshold for "cheap enough". Ask for one before the
run, or state the one used and why.

### Reading order

1. This section and [where things stand](#where-things-stand).
2. The decision-log entry on
   [two application paths](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first).
3. The [comparison of the Rust systems](research/isolation/research.md#comparison-of-the-rust-systems)
   and each system's "Evaluation, hardware and baselines" section in the
   same note, and seL4's IPC figures in
   [seL4 capabilities](research/isolation/sel4.md#capabilities-delegation-revocation-and-reuse).
4. [Candidate isolation layers](research/isolation/application.md#candidate-isolation-layers)
   and the [property-test verdict](research/isolation/application.md#capability-layer-property-test-r06-i06-i15).
5. The [lab inventory](environment.md).

### Host rules

The owner runs this repository's sessions on a shared host with little free
memory, coordinated by the Project orchestration session.

- **Builds.** Single-file `rustc` builds only, never cargo, one at a time.
  Each build must refuse to start below 5,000 MB of free memory. On
  2026-12-06 the owner ruled that these builds may run at any time, even
  while another lane has a Codex round or a compile running. As relayed
  by the orchestration session, his words were: "my-os-research only builds small minor
  applications. These should be allowed any time." In that session's
  reading, the rule covers only those builds. Cargo, a VM or a Codex
  round still need that session's go. When free memory dips below the
  limit, wait for it to recover.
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

Reordered on 2026-12-06, after the owner made maximum performance for
selected apps a research priority
([working assumption](decision-log.md#2026-12-06---maximum-performance-for-selected-apps-is-a-research-priority)).
The work that gates the wall-less path comes first. Next comes work on
the three measured kinds of app: builds (cache and memory, then core
use, which serves all three), games (GPU placement) and local inference. Each evaluation may reorder,
merge or drop them. Experiment candidates end with a proposed verdict. Before
the run, the owner confirms it and sets any threshold, as in the
[local-inference conditions](research/local-inference/application.md#three-conclusions-to-reach).

- **Security against hostile applications (R25–R32, I17–I19).** Start
  with R25, which together with the boundary probe decides the wall-less
  path: can wall-less apps keep secrets from each other, and at what cost?
  Without an affordable mitigation, R25 documents that leak exactly, as an
  [accepted weakness](decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness).
  Verify the leads and write `research/security/research.md`. Go deep only
  on the five angles inside the threat model, and frame the threat-model
  question for the synthesis.
  [Scope, questions and leads](research/security/application.md)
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
- **Core use on the desktop (R13–R18, I21).** Added on 2026-12-06 at the
  owner's request, beside the cache and memory work: on the 5800X3D all
  eight cores share one L3 cache, so core placement and cache contention
  cannot be studied apart. First search the Internet for research ideas
  and verify the leads, starting from the six seed entries, and write
  `research/core-use/research.md`. Then propose the first experiment: a
  selected foreground app beside a parallel build, with default
  scheduling, lower background priority, reserved cores with and without
  sibling threads, and an added L3-thrashing neighbour. Verdict: reserved
  cores that hold the foreground tail within the owner's threshold make
  core reservation a candidate mechanism. A tail that degrades on reserved
  cores once the L3 neighbour runs makes cache and bandwidth control a
  precondition.
  [Scope, questions and leads](research/core-use/application.md)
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

- **Barrelfish (R03).** Start with the original multikernel paper linked in
  the seed. Identify an operation the authors measured, the shared-state
  baseline, and the topology on which the result depended. Capture the
  evidence and limits in `research/barrelfish/research.md`. In
  `application.md` frame one question about coordinating resource allocation
  on the project's PC. Record the core-complex and cache topology of each
  machine first, since the result depended on topology.
  [Barrelfish lead](research-backlog.md#research-leads) ·
  [Existing allocator question](research/exokernel/application.md#open-questions)
- **Observe device capabilities under Linux (I15).** The owner boots a
  Linux live system on the workstation, without installing it, and records
  `lspci -vvv` and `/sys/kernel/iommu_groups`. Verdict: state which devices
  offer FLR and ATS. Also state whether the I225-V must share an ownership
  unit with the chipset's USB and SATA controllers. The result settles the
  open capability rows of the
  [containment verdict](research/isolation/application.md#driver-containment-and-recovery-i15-r08).
- **Capability-layer follow-ups (R06, I06, I15).** Two small items from
  the 2026-12-06 verdict; the third, a move-only split of
  `properties_harness.rs`, was done the same day. First, return a lost
  write's bytes only to its submitter, or only to a subject with Read on
  the frame, and show that the random test's count of such writes drops
  to zero. Second, add a faulty-device mode in which the device may post
  late, duplicate or misdirected completions, so that `break_wrong_ring`
  and `break_generation` fail the random test. Verdict: state whether the payload rule closes the gap
  without breaking replay. For the faulty-device mode, report the
  generation widths and the lateness the run exercised, counted as the
  number of times a tag was reused before a late entry arrived. A g-bit
  generation rejects such an entry only while that number is between 1
  and 2^g − 1; every finite width repeats. A necessary width therefore
  follows only from a stated bound on that number and the assumption that
  enforces it, such as the drain rule or a device timeout. Without one,
  report only the widths and bounds tested.
  [Verdict](research/isolation/application.md#capability-layer-property-test-r06-i06-i15)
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
