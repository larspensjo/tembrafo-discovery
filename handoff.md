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

Later on 2026-12-06 the boundary probe ran. A small Rust UEFI kernel took
one CPU in a QEMU guest under WHPX, and a Windows program cross-checked it
on the same machine. A review the same day fixed the probe's timer
ordering, its firmware handover, its failure reporting and its call
baselines, and the probe was measured again; block medians moved by about
0.3 ns or less. Mean costs, in the guest: a call into another component
1.13–1.40 ns, a system call round trip in the minimal kernel 20.7–21.6 ns,
with a hot capability check adding 0.55–0.91 ns to it, and a round trip
into another address space 183–216 ns with PCID off over seventeen VM
boots. A request and reply over two cache lines to another core takes
84–92 ns natively. Rows that switch address spaces vary between boots of
the same binary (all of them up to 1.4 times slower in four boots of
seventeen), and code placement alone moves call rows by 0.2–0.5 ns.
Against a threshold and workload this session chose (1 % of a 1 µs
request budget), only calls and the check fit on every request; system
calls, address-space and cross-core round trips need batching. These are
guest results: Windows itself runs under Hyper-V, no run varied
virtualization or mitigations, and the probe has none. One bare-metal
boot on 2026-12-07 matched the guest except for the address-space round
trip, 163 ns instead of 183–198 ns; the CPU reports no PCID, so that is
this machine's switch cost. What R25's mitigations add has to be
measured. The probe
gives the wall side of the two-paths decision; the saving from the
wall-less path also depends on how often the selected apps cross, which
is unmeasured, and on R25.
[Probe results](experiments/boundary-probe/README.md) ·
[Verdict](research/isolation/application.md#boundary-probe-r05-r06)

On 2026-12-07 R25 and R26 covered leaks through shared hardware on the
workstation, from AMD bulletins and whitepapers, Linux v7.3 and the
original papers; the owner's review the same day corrected eighteen
points. A kernel that keeps hostile apps apart on Zen 3 must close
Inception on every kernel entry, either by untraining the return
predictor and using a safe return, or by IBPB with a return-predictor
fill. It adds VERW to every exit (TSA), and IBPB with a fill to every
switch between hostile address spaces. Hostile domains must not share a
core, because SQUIP has no fix. None of these barriers clears the L1 or
L2 caches for the next domain on the same core. Published parts exist
for other Zen 3 chips: 738–808 cycles per IBPB, 94 per fill, and 29–35 %
in UnixBench for IBPB on every entry. No complete crossing has been
measured, and the probe ran with no mitigation. The workstation's loaded
microcode, `0x0a201205`, is older than the TSA fix needs; Linux could
load a newer one at boot, but the probe cannot. Time protection closes
cache channels by colouring and flushing. Haswell could not flush its L1
alone, and no x86 CPU read resets its prefetchers. How the 5800X3D maps
addresses to L3 sets is undocumented. No published mitigation set makes
wall-less apps confidential from each other on Zen 3. AMD itself prefers
separate address spaces where isolation is needed, and its PSF can
mispredict a mask a sandbox loads from memory. So the accepted weakness
applies, as a conservative policy: everything the shared space maps
readable is treated as exposed, while the kernel's and walled apps'
secrets remain requirements that still need evidence. On the GPU, NVIDIA
is not affected by LeftoverLocals, but video memory must be zeroed
between clients, and an L2 channel between time-sliced clients was shown
on other Ampere and Ada GeForce cards.
[Findings](research/security/research.md) ·
[Verdict](research/security/application.md#shared-hardware-leaks-on-the-workstation-r25-r26-i19)

Later on 2026-12-07 the boundary probe gained mitigation rows. Its
mitigated paths copy Linux v7.3 on Zen 3, including the alias thunks for
safe RET, which the probe places at run time. The owner's review the same
day found that the first build reached its variants through an indirect
jump and let policy A's IBPB helper return without the thunk; six boots
of the fixed build replaced the first six, which are kept as superseded.
Two policies were timed, each with VERW on exit, against the same path
unmitigated in the same run. With safe RET (policy A) the minimal system
call rose from 21–31 to 42–59 ns (mean). With IBPB on every entry
(policy B) it rose to 230–270 ns. A round trip into another address space
rose from about 190 to 666–709 ns with policy A and IBPB at each switch,
and to 1,022–1,102 ns with policy B and IBPB at each switch as planned;
reusing B's entry IBPB at the switch would cost 616–670 ns, a candidate
whose protection is not established. At the 10 ns yardstick, a policy-A
system call needs a batch of five requests instead of three and a round
trip about seventy. VERW cost 1–2 ns, but the guest runs the host's
microcode, which lacks the TSA fix. Hyper-V hides the microcode
revision, ignores the probe's `DE_CFG` write and may execute the MSR
writes itself. For the bare-metal run the owner chose on 2026-12-07 that
the probe loads the TSA microcode itself.
[Mitigation rows](experiments/boundary-probe/README.md#mitigation-rows-in-the-guest-2026-12-07-r25) ·
[Verdict](research/security/application.md#mitigation-verdict-guest)

## Next step

**Time the required mitigations at the boundaries (R25, I19, R05, R06).**
*Proposed on 2026-12-07 by the session that ran R25 and taken up the
same day. Items 1, 2 and 4 are done for the guest, with the review fixes
of that day. On item 3 the owner answered "A" at 15:10: the probe loads
`0x0a201211` itself, for that boot only, under three conditions the
orchestration session set
([answer and conditions](research/security/application.md#open-owner-questions)).
Next: check whether the Ubuntu image on the stick holds AMD's family-19h
microcode file (if not, ask before any download), write the loader, test
its parsing and refusal path in the guest, then the bare-metal boot,
which needs the owner's word and the orchestration session's all-clear.
Item 5 follows the bare-metal run. A VM run needs the orchestration
session's go.*

Question: on the workstation's Ryzen 7 5800X3D, what do the Zen 3
mitigations that a kernel must apply between hostile applications add
to a system call and to a round trip into another address space? With
them, which crossings still fit on every request at the 1 % yardstick,
and how large must a batch be for the rest?

### Why this step (evaluation of 2026-12-07)

The [two-paths decision](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)
waited for the probe and R25. Both have reported. R25 settled the
wall-less path's confidentiality: none on Zen 3, so the
[accepted weakness](decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness)
applies. What it could not settle is the price of walls: the probe ran
without mitigations, and R25 found the required ones and published costs
of their parts on other Zen 3 chips, but no complete crossing. Three candidates were compared:

1. **Mitigation rows in the boundary probe.** Paired rows for a complete
   system call and a complete address-space round trip under each
   mitigation policy, with the parts kept only for attribution. The code is a
   small change to an existing probe, the guest run needs one go, and
   the bare-metal run joins the USB session. It gives the wall side of
   the decision with the costs a real kernel pays.
2. **Crossing rates of the selected applications.** The other unknown
   in the decision: how often games, inference and builds cross. It
   needs administrator tracing on Windows or a Linux live system, and
   the rates only approximate what the apps would do on Tembrafo's
   interface.
3. **The other four security angles (I17, R27, R28, R29).** Literature
   only, and needed for the threat-model synthesis, but none gates the
   two-paths decision.

Recommendation: the mitigation rows, run in the guest now and on bare
metal with the USB stick. On 2026-12-07 the owner prepared a Verbatim
64 GB stick with three partitions: the probe, an Ubuntu 26.04.1 live
system and a backup partition that also holds the Linux collection
script. Both boots ran that day with the current probe, before the
mitigation rows exist. The CPU reports no PCID, so there are no PCID
rows to take, and the firmware loads microcode `0x0a201205`, below the
TSA revision ([results](experiments/boundary-probe/README.md#bare-metal-run-on-2026-12-07)).

### What is settled

- **Owner decisions.** Hardware walls first for every application; the
  wall-less path waits for the probe and R25, and both have now reported
  ([decision](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)).
  Speculative leaks among wall-less apps are an accepted, documented
  weakness; leaks of the kernel's or walled apps' secrets are not
  ([decision](decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness)).
  On 2026-12-07 the owner confirmed that R25 leaves the two-paths
  decision unchanged
  ([answer](research/security/application.md#wall-less-apps-no-published-confidentiality-on-zen-3)).
- **R25's verdict.** The required mitigations per crossing, the exact
  weakness of the wall-less path, and the proposed measurement
  ([verdict](research/security/application.md#shared-hardware-leaks-on-the-workstation-r25-r26-i19)).
- **The probe.** Paired rows alternate within one run, block means are
  the sustained cost, and builds are identified by their `.text` hash
  ([README](experiments/boundary-probe/README.md)).

### What the step should produce

1. The rows of the
   [proposed measurement](research/security/application.md#mitigation-measurement),
   paired like the capability check, keeping `unsafe` in the probe's
   marked hardware files.
2. A guest run after the orchestration session's go. Report whether
   Hyper-V intercepts the MSR writes; if it does, the guest figures for
   IBPB and `SPEC_CTRL` are the hypervisor's, not the CPU's.
3. A bare-metal run of the mitigation rows from the stick
   ([checklist](experiments/boundary-probe/README.md#the-boot-checklist-as-it-ran)).
   Copy the new `BOOTX64.EFI` to `PROBE` and the earlier report off it
   first. The firmware loaded `0x0a201205` on 2026-12-07, below the TSA
   revision `0x0a201211`, and the probe loads no microcode, so VERW
   would be timed without its clearing effect. The owner chose on
   2026-12-07 that the probe loads the microcode itself (status above).
   Record the revision of every run.
4. Results in the probe's README, and the verdict in the
   [security candidates](research/security/application.md) and the
   [probe verdict](research/isolation/application.md#boundary-probe-r05-r06):
   the sustained mean of each complete crossing against the 10 ns
   yardstick, and the smallest batch that keeps it under 1 % of a core.
   The verdict assumes hostile domains may follow each other on a core
   without a cache flush, until the owner answers the threat-model
   question.
5. Ask the owner whether the mitigated costs change the two-paths
   decision; after R25 the owner kept it unchanged; the price of walls
   with mitigations is still unmeasured. Do not add a decision-log entry unless the owner accepts
   one.

### Reading order

1. This section and [where things stand](#where-things-stand).
2. The [R25 verdict](research/security/application.md#shared-hardware-leaks-on-the-workstation-r25-r26-i19)
   and the [Zen 3 table](research/security/research.md#speculative-and-shared-core-leaks-on-zen-3-r25).
3. The [boundary probe README](experiments/boundary-probe/README.md),
   its paired capability-check rows and its limits.
4. The [CPU security features observed](environment.md#cpu-security-features-observed-2026-12-07)
   in the lab inventory.

### Host rules

The owner runs this repository's sessions on a shared host with little free
memory, coordinated by the Project orchestration session.

- **Builds.** Single-file `rustc` builds only, never cargo, one at a time.
  On 2026-12-06 the owner ruled that these builds may run at any time,
  even while another lane has a Codex round or a compile running. As
  relayed by the orchestration session, his words were: "my-os-research
  only builds small minor applications. These should be allowed any
  time." Cargo, a VM or a Codex round still need that session's go.
- **Low memory.** Do not pause or refuse a build or an approved VM boot
  for low free memory. On 2026-12-07 the owner said, as relayed by the
  orchestration session: "Please don't do that. Try to continue anyway.
  It is fine if applications are paged." Read free memory before each
  build or boot and record it with the results, so a measurement taken
  while the host was paging can be seen as such. The 5,000 MB refusal
  in earlier build recipes is history, not a rule.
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
The work that gates the wall-less path comes first; on 2026-12-07 R25
reported, the mitigation rows became the next step, and the bare-metal
session and crossing rates complete the probe.
Next comes work on
the three measured kinds of app: builds (cache and memory, then core
use, which serves all three), games (GPU placement) and local inference. Each evaluation may reorder,
merge or drop them. Experiment candidates end with a proposed verdict. Before
the run, the owner confirms it and sets any threshold, as in the
[local-inference conditions](research/local-inference/application.md#three-conclusions-to-reach).

- **Bare-metal session on the workstation (R05, R06, I15).** Done on
  2026-12-07 with the current probe and Ubuntu 26.04.1. On bare metal a
  round trip into another address space took 163 ns (mean 160 ns) and
  stays a per-batch boundary at the 1 % threshold. The CPU reports no
  PCID, so PCID rows cannot be taken. All three devices advertise FLR,
  none has ATS, and the I225-V shares an IOMMU group with the chipset's
  USB and SATA controllers
  ([results](experiments/boundary-probe/README.md#bare-metal-run-on-2026-12-07)).
  The firmware had no task register, so that restore path is still
  untested. The mitigation rows' bare-metal run belongs to the next step.
- **Crossing rates of the selected applications (R05, R06).** Added on
  2026-12-06. Count the system calls and inter-process messages per
  second that a game, a local-inference run and a build make, with
  administrator tracing on Windows or `perf trace` on a Linux live
  system. Verdict: for each app, the share of a core the probe's
  crossing costs would take, and whether the wall-less path's saving
  exceeds the 1 % threshold. Rates on Windows or Linux only approximate
  what the apps would do on Tembrafo's interface.
- **The other security angles (I17, R27, R28, R29).** Added on
  2026-12-07, after R25 and R26. Verify the leads for hints that cross
  budgets, DMA isolation, capabilities and the trusted path, give each
  its first findings in `research/security/research.md`, and settle the
  threat-model question R25 framed (cache channels between walled apps
  on different cores).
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
