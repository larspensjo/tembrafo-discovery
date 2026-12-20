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

On the evening of 2026-12-07 the probe ran on bare metal with its
microcode loader, which the owner's review of the same day had made
stricter. It timed every row on the firmware's `0x0a201205`, loaded
`0x0a201211` on the three processors it measures (the SMT sibling read
the new level before its own write), and timed every row again. With the
TSA fix, VERW took about 145 ns instead of 2.5 ns. A policy-A system call
rose from 20 to 189 ns (mean), a batch of nineteen requests at the 10 ns
yardstick, and a policy-A round trip into another address space from 160
to 985 ns, a batch of ninety-nine: one such round trip costs about a
whole 1 µs request. On the old microcode, in the same boot, the same
crossings cost 44 and 587 ns. The new microcode also accepts SBPB, which
by Linux's test means the IBPB extension against Inception. The guest
had overstated the round trip on the old microcode (666–709 ns). One
boot only.
[Bare-metal rows](experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25) ·
[Verdict](research/security/application.md#mitigation-verdict-bare-metal)

At about 20:40 the same evening the owner kept the two-paths decision
unchanged and confirmed the crossing rates as the next measurement, on
the Meridian game and a complete build.
[Answer](research/security/application.md#open-owner-questions)

On 2026-12-08 a second review of the staged loader raised twelve
findings; all held and were fixed. A load that changed some processors
but not all now ends as an incomplete run instead of a clean refusal; a
failed processor count, a failed `SPEC_CTRL` restore and a firmware
error while reading the microcode file now make the run incomplete; a
later takeover honours a task register the firmware loaded since. Four
native tests failed first, and nine guest boots, five of them with a
planted fault, ended as written down beforehand. The fixed probe has
run only in the guest. The owner answered "A": no bare-metal re-run now,
so the evening's figures stay tied to the build that produced them.
[Review results](experiments/boundary-probe/README.md#review-of-2026-12-08) ·
[Answer](research/security/application.md#open-owner-questions)

## Next step

**Count how often the selected applications cross (R05, R06).**
*Confirmed by the owner on 2026-12-07 at about 20:40 (answer "A",
[recorded](research/security/application.md#open-owner-questions)): the
two-paths decision of 2026-12-03 stands unchanged, and crossing rates
are the next measurement. The owner named the workloads: the Meridian
game (the OML engine with the spaceship bundle) and a compiler run or a
complete build. The design was proposed to the orchestration session the
same evening and accepted with conditions: the build is the
discord-wrapper workspace at a committed revision in a folder that session
prepares, with its own scratch target directory; no symbol download for
now; trace files stay under `%TEMP%` and only aggregates reach the
repository. The counter sampler, the analysis tool and the administrator
script are written, and the counter pilot on a small rustc build ran the
same evening ([experiment](experiments/crossing-rates/README.md)).
The owner then ran a 30 s test trace, on which the trace analysis was
written and tested, and two traces of ordinary desktop load (many
applications open, user active; not an idle baseline): about 187,000
system calls per second machine-wide, 3.5 % of one core at 189 ns, led by
Task Manager. Three untraced release builds of discord-wrapper followed
the same night: 89–94 s each, about 2 million I/O operations (0.35 % of
the build's CPU if each became a 985 ns round trip). They exposed a
pid-reuse fault in the analysis, fixed in `crossings.rs` and, on
2026-12-08, in `etw.rs`. The two traced builds (B1, B2) ran on the
morning of 2026-12-08 with the owner's elevated shell; the owner's
Discord reader was open during both. The owner's review of the
crossing-rate tools the same morning raised eight findings, among them
faults in the trace script's cleanup and the sampler's start condition,
and asked for the build figures to be relabelled as a model calculation
rather than a bound. All eight held and are fixed in the working tree,
each with a test that fails without its fix: the trace script stops each
session on its own and keeps the part files when a stop is uncertain;
the sampler waits for a ready file the trace script writes; the
analysis selects the one process the sampler started, stops counting
a process at its end, prices system calls, file requests and GPU events
apart, and refuses a window whose workload failed. The build figures
are now an illustration, their lost events unknown. Corrected after the
owner's third review (2026-12-08): the 0.73–1.09 % of the build's CPU
given before was what the mitigations cost, not what the wall-less path
saves. Replacing each crossing by a same-space call of about 1 ns would
save 0.43–0.71 % with the kernel still walled (file requests only).
If system calls became calls too, 0.84–1.27 % with each file round trip
added to the system calls, or 0.76–1.13 % with each replacing one (the
owner's review of 2026-12-08), on either side of the 1 % yardstick under
both rules, under unverified mappings. These are scenarios from two
builds, not one measured range: file events and CPU time from B1 (whole
build), system calls from the first 57.4 s of B2, the higher figure
adding the machine's calls in B2's remaining 36 s, background included
([priced rows](experiments/crossing-rates/README.md#traced-builds-2026-12-08)).
The rewritten script's 30 s test trace ran at 13:41 the same day: start,
ownership check (A8), stop and merge worked, 0 lost events
([result](experiments/crossing-rates/README.md#test-trace-of-the-rewritten-script-2026-12-08)).
The third review's sixteen findings all held and are fixed in the working
tree, each with a test that fails without its fix: among them a run lock
so that two invocations cannot stop each other's sessions, a cleanup
command limited to one run's files, and a capture plan of one continuous
trace per build, since overlapping windows are impossible. Committed as
c2d63d9 (not pushed). On 2026-12-09 the idle baseline and both build
traces ran, each a whole capture with 0 lost events
([results](experiments/crossing-rates/README.md#idle-baseline-and-whole-build-traces-2026-12-09)).
The build with system calls made 13.44 M, below the predicted 15–22 M:
the 17.46 M provisional sum and every range built on it (the upper ends
above) are withdrawn. Priced from that one build: saving 0.35–0.72 %
with the kernel still walled; in the kernel's space 0.63–0.92 % of the
trace's CPU time (729.6 s) or 0.78–1.15 % of the sampler's (588.2 s), a
23 % gap not fully explained; mitigation cost 0.54–0.99 %. These carry
two qualifications from the owner's review of 2026-12-09: the trace's
counts and CPU run to the trace's end, 60.6 s past the root's exit
(one of 538 processes has no recorded end), while the sampler's CPU
covers 90.6 s around the build; and the dumps passed only a gross
truncation check. xperf's dump returns 262403 with an invalid-event
warning on every trace, not yet understood; the README's delete step
accepts that code for the dump only, and then only after a per-class
completeness check is recorded (`$dumpChecked`), with
`readme-commands.tests.ps1`. Next, each on the orchestration session's
go: the file calibration (done on 2026-12-12 as `fcal-1`, see the
candidates below) and the GPU calibration (the 60 s of idle counters ran at
16:53 as `idle-ctr-1`, then `idle-ctr-2`/`-3` at 1000/10000 ms: 78,280–
127,765 system calls/s against the idle trace's 29,222/s, not hands-off;
the 10000 ms run met the threshold written beforehand, but the
sampler's contribution stays unresolved; the build-time gap may be a
window artefact. Then `same-1` at 17:50, sampler and trace in the same
minute, owner hands off: counter 55,555/s against the trace's 69,561/s,
over unequal windows, so the order during the overlap is not fixed;
it rules out a 60,000/s undercount by the trace there, not a smaller
one. Then `same-2` on 2026-12-10 07:11, the trace counted over the
counter's own window on the idle machine: counter 0.995× the trace
(0.773× against its whole-span average), so the instruments agree on
system calls in that idle minute; context switches not compared; unequal
windows are a plausible, not shown, explanation for `same-1`, and the
build-specific question stays open, as no build has a trace count over
its counter window. The kernel's-space table with 5.75 M more calls is a
sensitivity case, not a bound; the measured figures stand), then Meridian; before any further build repeat the
analyzer must split the tree's counts and CPU at the root's exit
([planned runs](experiments/crossing-rates/README.md#planned-runs-proposed)).*

Question: how often do a game, a complete build and the idle machine
cross into the kernel and into what would be another application or
service on Tembrafo, per second, per frame and per compiled crate? At
the bare-metal costs (policy A with the TSA microcode: 189 ns per system
call, 985 ns per round trip into another address space), what share of
the run time would those crossings take, and does the wall-less path's
saving exceed the 1 % yardstick for either workload?

### Why this step

The [mitigation verdict](research/security/application.md#mitigation-verdict-bare-metal)
priced the walls: on bare metal, with the microcode that closes TSA, a
policy-A system call costs about 189 ns and a round trip into another
address space about 985 ns. The wall-less path would replace these with
calls of about 1 ns. Whether that saving matters depends only on how
often the selected applications cross; the build and desktop figures of
2026-12-07 and 2026-12-08 are a first, provisional answer for a build,
and Meridian is not yet measured. The owner expects a game's many GPU calls to matter; whether a
Vulkan frame crosses into the kernel for each call or only at submission
and presentation is to be measured, not assumed.

### What is settled

- **Owner decisions.** Hardware walls first for every application; the
  wall-less path is decided after the probe and R25, and on 2026-12-07
  the owner kept that unchanged after both the R25 verdict and the
  bare-metal costs
  ([decision](decision-log.md#2026-12-03---two-application-paths-hardware-walls-first),
  [answer](research/security/application.md#open-owner-questions)).
  Speculative leaks among wall-less apps are an accepted weakness
  ([decision](decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness)).
- **The costs to multiply by.** Bare metal, one boot, against the same
  path unprotected
  ([results](experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)):
  system call 20 → 189 ns (44 ns on the old microcode), round trip into
  another address space 160 → 985 ns (587 ns), a call into another
  component about 1 ns.
- **Tools on this machine** (checked 2026-12-07): `typeperf`, `logman`,
  `tracerpt` and `wpr` ship with Windows; the Windows Performance Toolkit
  10.0.26100 (`xperf`, `wpa`) is already installed, so nothing needs
  installing. The counters are localized (sv-SE), for example
  `\System\Systemanrop per sekund` and `\Tråd(*)\Kontextbyten/s`.

### What the step should produce (proposed)

1. **Counters, no administrator rights:** per process and per second,
   context switches (from `\Tråd(*)`), I/O operations and page faults
   (from `\Process(*)`), GPU engine running time, and system-wide the
   system calls and disk transfers. Windows counts system calls only
   system-wide.
2. **Kernel tracing, run by the owner in an administrator shell after
   the orchestration session has read the commands:** per process, system
   calls (`SYSCALL`), context switches, file and disk I/O, process
   creation and virtual allocation, and the DirectX kernel's GPU
   submissions, presents and synchronization (`wpr` GPU profile). System
   calls are traced only in short windows, and each workload also runs
   without tracing and with tracing but without `SYSCALL`, so the
   tracing's own cost shows as the difference; a window with lost
   events is flagged.
3. **Workloads:** an idle baseline; Meridian, started by the owner after
   its load, in a steady scene, with frames counted from its presents;
   and a clean release build of one lane's Rust workspace, which the
   orchestration session arranges, counted per compiled unit.
4. **The GPU answer:** system calls and kernel GPU submissions per
   frame, on the render thread and in total, with the hardware GPU
   scheduling state recorded.
5. **Results** in a new `experiments/crossing-rates/` README: crossings
   per second, per frame and per crate, times the probe's costs, as a
   share of the run time, with the spread over windows and repeats. Which
   Windows operation would become a cross-application call on Tembrafo
   is an assumption, stated per row. The verdict goes to the
   [probe verdict](research/isolation/application.md#boundary-probe-r05-r06).
6. Ask the owner whether the rates change the two-paths decision. No
   decision-log entry unless the owner accepts one.

### Reading order

1. This section and [where things stand](#where-things-stand).
2. The [bare-metal mitigation verdict](research/security/application.md#mitigation-verdict-bare-metal).
3. The [probe verdict](research/isolation/application.md#boundary-probe-r05-r06)
   and the [two-paths option](research/isolation/application.md#option-d-two-application-paths).
4. Before Meridian, [record the owner's choice in the run plan](experiments/crossing-rates/README.md#planned-runs-proposed)
   on the optional [slow-frame analysis](research/workstation-performance/application.md#one-addition-to-the-meridian-analysis).
   Including it requires analyzer work and tests before capture.

### Host rules

The owner runs this repository's sessions on a shared host with little free
memory, coordinated by the Project orchestration session.

- **Builds.** Single-file `rustc` builds only, never cargo, one at a time.
  On 2026-12-06 the owner ruled that these builds may run at any time,
  even while another lane has a Codex round or a compile running. As
  relayed by the orchestration session, the owner's words were: "my-os-research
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
reported, the mitigation rows ran in the guest and on bare metal, and the
crossing rates became the next step.

**Question of 2026-12-10, run 2026-12-11 (owner, through the
orchestration session):** where does the traced discord-wrapper build's kernel and
system time go: process creation and exit, file open, close and metadata,
filter drivers and the scanner's process, memory management, the rest,
set against user-mode CPU and wall time? Prompted by the owner's
observation of about 15 years ago that the same server built in half the
time on Ubuntu as on Windows. Cheaper crossings are modeled to save
0.35–1.15 % of `build-sys-2`'s tree CPU (model estimates: file-event
mapping, service placement and denominator vary; system call entries
alone at the probe's 189.1 ns are 0.348 %), so a large factor would more
likely come from the work behind the crossing, or from waiting (a
synchronous scan blocks the build while the scanner's process does the
work). The owner's review of 2026-12-11 led to analyzer fixes and a dated
amendment of the predictions, before any run. Run on 2026-12-11: a 30 s
test trace and one build trace with CPU samples and stacks, both complete
([results](experiments/kernel-time-split/README.md#results-2026-12-11)).
Kernel share 17.6 % of the build's sampled CPU. The filter manager is on
65 % of its kernel stacks (predicted 10–40 %, refuted). The scanner's own
filter is on 3.8 %, its process uses 8.5 % as much CPU as the build, and
the waits it ended are 0.45 % of the measured thread time (predicted
1–10 %, refuted). The crossing model is 1.9 % of the kernel time. Wall
time is not analysed. The next steps are the owner's: a scanner
exclusion or Dev Drive A/B, symbols for a function-level split inside
fltmgr.sys, or the Linux build. At about 14:19 the owner chose option A
through the orchestration session: Meridian's crossing rates, in three
steps (file-event calibration, GPU calibration, the Meridian trace); the
Dev Drive, symbols and the Linux build are not approved.

Step 1 ran on 2026-12-12 at 12:03 as `fcal-1`, with the orchestration
session's go and the owner at an elevated shell. It ran
[`file-calib.rs`](experiments/crossing-rates/file-calib.rs) and was
judged against the
[predictions committed beforehand](experiments/crossing-rates/README.md#file-event-calibration-prepared-2026-12-11-not-run).
The run is valid: 0 lost events, the completeness check passed, and the
baseline phases have identical file events (system calls 742 and 741).
Six of eight phases held their file-event predictions. Closing a file's
last handle gives one Cleanup and one Close. Cached reads and writes are
traced once per call. Closing a handle that is not the last makes no
file event.

`flush` and `create-delete` refuted theirs. The paging flags on the
flush's 402 excess writes and on the journal reads are observed. That
the extra queries come from the kernel is inferred from their separate
request packets, not shown.

System calls clearly missed the predicted range in three phases.
`flush` was slightly above it, 2.05 per call, which is left
unclassified because no tolerance was set for 200 calls. Both are
recorded only
([result](experiments/crossing-rates/README.md#result-fcal-1-2026-12-12)).

- **Correction of 2026-12-13.** The rule written beforehand named the
  wrong row for pricing each call once. A dated correction under that
  rule, chosen by the owner ("A"), names "without `Close`": one Cleanup
  per last-handle close, which does not count closes of other handles.
  The rule itself is kept as committed.
- **Waiting for the owner.** Revising `FILE_REQUESTS` and re-pricing the
  build rows, to be shown with the old and new figures side by side.
  The fcal-1 result suggests a possible overcount in the builds but
  cannot correct it. The saved build counts combine, for example,
  ordinary and paging writes in one `Write` total. So a re-pricing from
  kind totals is a sensitivity estimate. A measured correction needs
  build counts split by the relevant flags.
- **Trace files.** The trace, dump and sampler files stay under `%TEMP%`
  until the owner's review.

Step 2, the GPU calibration, was prepared on 2026-12-13 after the owner
said to continue with the next phase. The program
[`gpu-calib.cpp`](experiments/crossing-rates/gpu-calib/gpu-calib.cpp)
has eight phases of known submits, presents and host signals. Its
predictions and run sheet are in the
[README](experiments/crossing-rates/README.md#gpu-calibration-prepared-2026-12-13-not-run).
The analyzer gained `--dxg-kinds`, a count of every DxgKrnl event kind per
process. The CMake build and an untraced dry run at F = 60 were done on
2026-12-13 at 08:22. Every phase printed its planned counts, with
`present_mode fifo`
([dry run](experiments/crossing-rates/README.md#gpu-calibration-prepared-2026-12-13-not-run)).
On 2026-12-19 the owner said to continue. `dxdiag` then showed hardware
GPU scheduling on, which contradicts the earlier inference of software
scheduling. The host was not quiet: another lane's cargo and rustc
builds and Codex were running, and Discord was open. At 22:53 the owner
said the machine was quiet, and `gcal-1` ran with the owner at the
elevated shell
([result](experiments/crossing-rates/README.md#result-gcal-1-2026-12-19)).
The run is valid on the recorded conditions: 0 lost events, the
completeness check passed, every stdout line was as planned, and the
trace script ended with `exit 0 (merged)`. The owner has not confirmed
that the window stayed visible or that they kept hands off. The
baselines differ in context switches, which were not a predicted
quantity. On 2026-12-20 the owner accepted the run as valid.

The mappings held one to one:
- One `Present` per `vkQueuePresentKHR` (0.998 per frame).
- One `QueuePacket` start per `vkQueueSubmit` call, not per command
  buffer (0.993).
- One CPU-signal event per `vkSignalSemaphore` (0.999).

Two things were refuted or unexpected:
- **A present adds about 16.9 queue packets per frame** in the program's
  process, so `p1` gave 17.9 against the predicted 1–6.
- **The old signal row double-counted:** it also counted each submit
  that carries no semaphore, so such a submit was priced in two rows.

A windowed FIFO frame costs about 61 system calls, and each extra submit
about one more, into `win32k.sys`. Draw calls are not tested.

On 2026-12-20 the owner said to fix the analyzer and delete the traces.
The analyzer revision:
- Frames are counted by `Present`.
- Host signals are counted from `SignalSynchronizationObjectFromCpu`.
- Submits are estimated as queue packets minus 16.9 per present.
- The priced GPU class is estimated submits plus presents plus host
  signals.

On the kept dump, before deletion, the estimate came within 0.2 per
frame of the true submits. A test covers the revision, and all 68 tests
pass. The trace, the dump and the sampler's files are deleted.

The constant holds only for this driver, hardware scheduling and a FIFO
window. Meridian's present mode must be recorded before its trace.
Step 3, the Meridian trace, is the next step. It needs the orchestration
session's go and the owner at an elevated shell.

A leftover from 2026-12-12 is still in `%TEMP%\crossing-rates`:
`fcal-1.csv` (1.5 GB) and its stdout file. It awaits the owner's word.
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
  untested. The mitigation rows ran on bare metal the same evening, with
  the TSA microcode the probe loads itself
  ([results](experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)).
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
  core reservation a candidate mechanism. If the tail degrades on reserved
  cores once the L3 neighbour runs, [check enforcement and compare cache
  and bandwidth controls with fewer build workers](research/workstation-performance/application.md#cache-and-bandwidth-controls).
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
