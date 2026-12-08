# Security against hostile applications

Status: questions framed 2026-11-30. On 2026-12-07 the angle on leaks
through shared hardware (R25, R26, I19) was verified and given a
[verdict](#shared-hardware-leaks-on-the-workstation-r25-r26-i19); its
findings are in [research.md](research.md). The same day the boundary
probe timed the required mitigations in the guest
([verdict](#mitigation-verdict-guest)). The other four deep angles
still have only the questions and leads below. Every system under
[Questions left to R05–R10](#questions-left-to-r05r10) links to verified
findings.

The [threat model](../../decision-log.md#2026-11-30---threat-model-hostile-applications-faulty-drivers)
treats applications as potentially hostile and drivers as potentially faulty.
The kernel and device firmware are provisionally trusted. The properties in
question are confidentiality, integrity and availability between one user's
applications, matching the
[single-user workstation](../../decision-log.md#2026-11-30---target-an-interactive-workstation).

## Scope

The owner chose on 2026-11-30 to give every angle a short map entry and to go
deep only on the five angles inside the current threat model. Widening the
threat model stays an open question with evidence for each side.

| Angle | Depth | Backlog |
| --- | --- | --- |
| Hints that cross budgets, and applications that lie in them | Deep | I17 |
| Leaks through shared hardware (CPU caches, SMT, GPU memory) | Deep | R25, R26, I19 |
| DMA isolation for application-owned queues and buffer reuse | Deep | R27; I04, R02, I15 |
| Capabilities: delegation, attenuation, revocation; agents as a case study | Deep | R28; I06 |
| User intent as permission, and the trusted path | Deep | R29, I18 |
| Isolation foundations and CVE evidence | Map | R05–R10 |
| In-process sandboxing | Map | R31 |
| Information flow control | Map | R30 |
| Mandatory access control and secure containers | Map | None |
| Supply chain and boot integrity | Map, widening evidence | R32 |
| Malicious devices and firmware | Map, widening evidence | R27 |

Every gap the [seed](../../sources/OS-Research-Seed.md#9-cross-topic-synthesis-relationships-worth-investigating)
names must map to an entry: side channels, DMA, denial of service, malicious
binaries, and unsafe code or FFI.

## Questions for the deep angles

**Hints that cross budgets.** Classify each existing hint by whether it
influences decisions only within the client's own budget or across budgets.
I01 hints stay within budget only while cache budgets are strictly partitioned
and contention for the backing device is bounded. The
[cache replay](../../experiments/cache-replay/README.md) gives each client a
private cache and no shared device, so its reversed hints hurt only the liar
by construction. I13 regeneration costs
cross budgets if the allocator compares them between clients. I16 lifetime
placement crosses budgets through cleaning cost on shared segments. I10
intents cross budgets by construction. Can the system bound the harm a lying
client causes to no more than what flooding alone could cause? Candidate
mitigations: normalise hints within each client's budget, charge the declarer
for the consequences, and audit claims against observed behaviour. Cao et
al.'s allocator is prior art: bad choices hurt only the chooser within its
cache share, yet competing readers still slowed each other through the disk.
[Competing-reader finding](../exokernel/research.md#related-research-on-caching-and-reclamation) ·
[Shared budgets](../../synthesis.md#application-knowledge-and-shared-budgets)

**Leaks through shared hardware.** What can an OS close by partitioning and
flushing, and what does each mitigation cost the foreground? Candidates are
cache colouring or flushing on domain switch, disabling SMT, and clearing GPU
local memory between clients. Note what can be observed on the development
PC: SMT is a firmware setting, and a Windows process cannot colour the cache.
Claim nothing about the RTX 3070 Ti beyond what vendor advisories state.
For the owner's possible wall-less application path, also ask whether a
specific runtime keeps applications that share an address space confidential
from each other on the workstation's CPU, under which hardware assumptions
(SMT, microcode, memory-subsystem attacks) and at what cost. Swivel's
WebAssembly hardening is the starting point. If no mitigation's cost is
acceptable, the owner accepts leaks among wall-less apps as a documented
weakness ([decision](../../decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness)). R25 should
then state the weakness exactly: which variants, under which hardware
settings, and what an app can read. Leaks of the kernel's or walled apps'
secrets are not covered by that acceptance.
[Option D](../isolation/application.md#option-d-two-application-paths) ·
[Limits of language isolation](../isolation/research.md#limits-of-language-isolation-against-hostile-code)
[GPU ownership](../../synthesis.md#gpu-ownership-and-task-placement)

**DMA isolation.** What does page-granular IOMMU protection guarantee when
mappings are shared, small objects share a page, or IOTLB invalidation is
deferred? Several Tembrafo candidates give hostile applications DMA reach:
assigned queues (R02), zero-copy transfer (I04), recycled device buffers and
cross-client GPU submission. The [revocation model](../../experiments/revocation/README.md)
requires completion before a buffer is reused. Reuse may also require IOTLB
invalidation. A Rust type can name the state "unmapped and invalidated", but
only the runtime can supply evidence for it. Thunderclap's malicious
peripheral belongs to the widening question, not this angle.
[Device-queue candidate](../exokernel/application.md#candidates-for-modern-evaluation)

**Capabilities.** The confused deputy motivates the angle. Compare Capsicum's
deployment in FreeBSD, Fuchsia's component capability routing and WASI. How do
the caretaker pattern and handle revocation work in practice? Verified kernel
revocation ([seL4](../isolation/sel4.md#capabilities-delegation-revocation-and-reuse))
and hardware revocation ([CHERI](../isolation/cheri.md#revocation-and-temporal-safety))
are covered in the isolation notes. A hypothesis to test: how far
does Rust ownership resemble a capability that can be delegated and revoked?
Case study: prompt injection turns an AI agent into a confused deputy. The
sources are preprints and workshop papers, so draw no conclusions yet.
[Secure bindings](../exokernel/research.md#problem-and-mechanism) ·
[Validity under revocation](../../synthesis.md#resource-validity-under-revocation)

**User intent and the trusted path.** Can a user action, such as choosing a
file in a powerbox picker, grant a scoped, revocable capability? Grants could
cover files, screen capture, keyboard and clipboard without ambient
permissions. Compare the EROS Trusted Window System, Qubes GUI isolation,
user-driven access control and desktop portals. Record what each demonstrated
and its limits: spoofing, habituation, and trusted input and output. When an
agent acts for the user, what counts as the user's intent?

## Shared-hardware leaks on the workstation (R25, R26, I19)

Result of 2026-12-07. The question: on the workstation's Zen 3 CPU, which
speculative and shared-hardware leaks must a kernel close between hostile
applications, and what does each mitigation add to a system call and an
address-space switch? Can wall-less apps keep secrets from each other at
a cost the owner accepts, and if not, what exactly can one read from
another? Evidence is in [research.md](research.md); statements marked
*inference* are this project's reasoning.

### What a kernel must add between hostile applications

The [accepted weakness](../../decision-log.md#2026-12-06---speculative-leaks-between-wall-less-apps-are-an-accepted-weakness)
does not cover the kernel's or walled apps' secrets, so on the walled path
these mitigations are requirements, not options (*inference*). Sources:
[Zen 3 leaks](research.md#speculative-and-shared-core-leaks-on-zen-3-r25),
[partitioning and flushing](research.md#what-partitioning-and-flushing-can-close-r25).

| Crossing | Required on Zen 3 | Published cost on Zen 3 | Probe can time it |
| --- | --- | --- | --- |
| Every kernel entry and return (SRSO) | Either *safe RET*: an untraining sequence on every entry and a safe return for every function return inside the kernel; or *IBPB on entry*, which on Zen 3 also needs a return-predictor fill. Both need the Inception microcode | Ryzen 5 5600G, microcode older than the fix: IBPB on entry cost 35.05 % (one core) and 29.35 % (all cores) in UnixBench, and one IBPB 738 cycles. Safe RET: only an EPYC 7763 server, from benchmark sites | Timed in the guest on 2026-12-07: safe RET +23–27 ns per system call, IBPB on entry +202–223 ns; on bare metal the same evening, see the [bare-metal verdict](#mitigation-verdict-bare-metal) |
| Every kernel entry | Retpolines (no Automatic IBRS before Zen 4); SMEP and SMAP; masking, or an LFENCE made dispatch-serializing, at bounds checks the caller controls | None found | Partly: retpolines only on the paths the probe has |
| Every return to user mode | VERW with a memory operand (TSA), effective only with microcode at least `0x0a201211` on this CPU | None found | Timed in the guest without the TSA microcode: +1 to +2 ns. On bare metal on 2026-12-07 the timed VERW row (with the 1.87 ns bare call) went from 2.50 to 144.62 ns (median) when the probe loaded `0x0a201211` ([bare-metal verdict](#mitigation-verdict-bare-metal)) |
| Switch between hostile address spaces | IBPB, with the microcode that extends it to branch types, then a 32-call fill of the return predictor | Ryzen 5 5600X: 808 cycles per IBPB, 94 per fill | Timed in the guest: IBPB 178–183 ns, with the fill 202–214 ns; +403 to +431 ns per round trip (two switches) |
| Sibling threads in different domains | STIBP; VERW before idle; SQUIP and the REP-string channel have no fix, so hostile domains do not share a core, or SMT is off | None found | A `SPEC_CTRL` write timed in the guest: 51 ns; on bare metal 34.43 ns (median) on both revisions |
| Successive domains on one core | Not covered by any row above: IBPB, the fill and VERW clear predictors and buffers, not the L1 and L2 caches. Closing it needs a cache flush with padding, or keeping hostile domains off a core in turn | Haswell, 2013: see the time-protection findings | Not proposed |
| Cores sharing the L3 | Optional, depending on the threat model: colour the L3 or use allocation masks; no isolation of memory bandwidth is possible | Haswell, 2013: 2.8 % on average with half the cache, unpadded | No; whether this CPU enforces masks needs a bare-metal check |
| Energy and frequency observations | Keep energy counters (RAPL) privileged; turning off core boost closes the frequency signal of Collide+Power at a performance cost, conditional on the threat model | None found | No |

The two SRSO rows come from Linux v7.3, which untrains on entry
(`UNTRAIN_RET`) before using the safe return, and whose `write_ibpb`
fills the return predictor on CPUs where IBPB leaves it intact. An LFENCE
stops speculation only where it is dispatch-serializing: Linux makes it
so on AMD by setting bit 1 of `DE_CFG`, and CPUID under Windows on this
machine does not report the "always serializing" bit. *As first written
(guest only, before the mitigation rows):* the probe neither set the bit
nor read it back. Since the mitigation rows of 2026-12-07 it sets the
bit while it owns the CPU, reads it back and restores `DE_CFG` at each
release. On bare metal the same evening, the firmware had already set
it (read back 1 in both phases), and CPUID reported LFENCE as always
dispatch serializing
([bare-metal report](../../experiments/boundary-probe/results/2026-12-07-baremetal-2.txt),
[probe limits](../../experiments/boundary-probe/README.md#limits)).

**The workstation as found on 2026-12-07, before the microcode loader.**
For what the bare-metal run showed that evening, see the
[bare-metal verdict](#mitigation-verdict-bare-metal). The microcode Windows loaded on 2026-12-07 is
revision `0x0a201205`, below the `0x0a201211` that Linux requires for
the TSA mitigation on this model and stepping. The firmware dates from
2022-02-25; AMD lists the TSA fix for this CPU family in firmware
package ComboAM4v2PI 1.2.0.E (2025-01-22)
([lab inventory](../../environment.md#cpu-security-features-observed-2026-12-07)).
Whether the loaded microcode extends IBPB against Inception is unknown:
on bare metal Linux finds out by trying an SBPB write to `PRED_CMD`, not
from CPUID, and Windows sees CPUID only through Hyper-V.
*Inference:* an OS that loads microcode itself at boot, as Linux does
from its firmware package (which holds `0x0a201211` for this CPU), can
apply the TSA fix without a firmware update. *Then:* the probe loaded
no microcode, so a probe run timed VERW without its clearing effect.
*Since the evening of 2026-12-07* the probe loads `0x0a201211` itself
for one boot, and the bare-metal run did so and accepted SBPB after the
load, so the loaded patch extends IBPB by Linux's test. Each run records
the revision it ran on.

*Measured in the guest on 2026-12-07*
([mitigation rows](../../experiments/boundary-probe/README.md#mitigation-rows-in-the-guest-2026-12-07-r25)):
the probe timed both SRSO policies as Linux v7.3 runs them on Zen 3,
each with VERW on exit, against the same path unmitigated in the same
run. **Policy A** (safe RET) raised the minimal system call from 21–31
to 42–59 ns (mean, six boots); **policy B** (IBPB on every entry) to
230–270 ns. A round trip into another address space rose from 186–207
to 666–709 ns with policy A and IBPB at each switch, and from 181–210 to
1,022–1,102 ns with policy B as planned, IBPB on entry and at each
switch; the IBPBs with their return fills make almost all of the
increase. VERW added 1–2 ns, but on microcode without the TSA fix, so
its clearing cost is still unmeasured. These are guest figures under
Hyper-V, which may execute the MSR writes itself. The bare-metal run
followed the same evening ([verdict](#mitigation-verdict-bare-metal)).
On the guest's figures, the walled path is therefore dearer than the unmitigated probe
showed, by about 23–28 ns per system call and 470–510 ns per
address-space round trip with policy A, and the wall-less path's saving
correspondingly larger.

### Wall-less apps: no published confidentiality on Zen 3

*Inference*, from the
[shared-address-space findings](research.md#confidentiality-in-one-shared-address-space):
no published and evaluated set of mitigations makes mutually hostile apps
in one address space confidential on Zen 3. The decision of 2026-12-06
therefore applies: if the wall-less path is built, it carries a
documented weakness. The checked format and compiler are not yet chosen,
so the statement is a conservative policy, not a demonstrated attack:

- **Who can read.** Any wall-less app, through code the local compiler
  produced from its checked format.
- **What to treat as exposed.** Everything mapped readable in the shared
  address space: other wall-less apps' data and the runtime's own.
  Whether a given byte can actually be recovered depends on the code the
  compiler generates and on a channel the app can observe.
- **What stays a requirement.** The kernel's and walled apps' secrets
  must stay confidential, and that still needs evidence. Supervisor-only
  mappings stop Meltdown, which AMD states does not apply to its
  processors, but not Spectre gadgets in the kernel that a call from the
  app steers into reading the kernel's own data. Walled apps' memory is
  in other address spaces, which the mitigations above protect.
- **Through which variants.**
  - Branch-direction misprediction (Spectre v1) past the compiler's
    bounds checks. A mask the compiler *loads* from memory can be
    mispredicted by PSF unless PSFD or SSBD is set, as in AMD's example;
    a mask encoded as an immediate has no such load.
  - Poisoned branch-target, return and return-stack predictors (Spectre
    v2, Inception) between apps. A call from one wall-less app to
    another does not pass through the kernel. IBPB is the strongest
    predictor barrier on Zen 3, needs a separate return-predictor fill,
    and is a privileged register write.
  - Store bypass (Spectre v4), unless SSBD is set for every thread of
    the shared space.
  - SQUIP and other contention channels, when two wall-less apps run on
    the two threads of one core.
- **Under which settings.** With current microcode and every kernel
  mitigation above, because those act at kernel crossings and
  address-space switches, which wall-less calls skip.

**What would close it, and the price.**

- *Separate address spaces*, AMD's own recommendation for "where
  isolation is required": that is a wall, at the probe's 183–216 ns per
  round trip plus the mitigations above.
- *A Swivel-style compiler* with no SMT sharing: 47.3 % more execution
  time on average (geometric mean) on its SPEC subset, about 68 % of the
  original throughput, on Intel and never evaluated on AMD. Swivel leaves
  store bypass to SSBD; on Zen 3, PSF needs PSFD or SSBD as well, and a
  configuration counts as confidential only with evidence for both. It
  would also need a predictor flush between apps, which on Zen 3 only
  the kernel can issue. *Inference:* for the selected kinds of app
  (games, inference, builds), whose point is speed, a slowdown of that
  size outweighs the crossings it saves unless crossings dominate their
  time, which has not been measured.
- *Several shared spaces* (*inference*, a candidate): wall-less apps that
  may read each other share one space, and different groups sit in
  different spaces, like Cloudflare's trust cordons. Within a group the
  weakness stands; between groups a wall costs a round trip.

*Inference*, on placement: running wall-less apps in the kernel's address
space would expose the kernel's secrets to the same variants, which the
acceptance does not cover. That supports a separate user-mode space,
already the option the decision log returns to the owner.

**Owner's answer, 2026-12-07.** Asked whether these findings change the
[two-paths decision](../../decision-log.md#2026-12-03---two-application-paths-hardware-walls-first),
the owner chose the option "no change". As presented to the owner, that
option read: the decision already allows for both outcomes, the
mitigations make the wall-less path more attractive for speed, the
missing confidentiality confines it to trusted code, and the
mitigations' unknown cost is for the next measurement to settle. No
decision-log entry was added.

### GPU between clients (R26)

Games and local inference, two of the selected kinds of app, share the
RTX 3070 Ti. *Inference*, from the
[GPU findings](research.md#gpu-leaks-between-clients-r26): a driver
Tembrafo owns must zero video memory before giving it to another client
and keep performance counters and memory-usage queries privileged. An L2
channel between time-sliced clients was shown on other Ampere and Ada
GeForce cards, with the Linux driver current in 2023; closing it by
flushing the L2 at a context switch depends on driver support that no
source documents, at an unmeasured cost. Whether a TLB channel exists
between time-sliced GeForce clients is open: the TLB channel found so
far ran across MIG partitions on data-centre cards. Not sharing the GPU
in time between mutually hostile clients avoids both. No source tested
an RTX 3070 Ti or the workstation's Windows driver.

### Mitigation measurement

*Status, 2026-12-07:* built and run in the guest, and run again after a
review found two faults in the first build
([results](../../experiments/boundary-probe/README.md#mitigation-rows-in-the-guest-2026-12-07-r25),
[verdict](#mitigation-verdict-guest)). For the bare-metal run the owner
chose that the probe loads the TSA microcode itself
([answer](#open-owner-questions)). The loader was written and tested in
the guest the same day: the file comes from the Ubuntu image on the
stick, and its patch matches Linux v7.3's digest. In the guest it
refused, as it should, and after the owner's review of the same day it
also writes an SMT sibling at the patch's level, recovers a #GP on any
processor and reads every level before phase 1
([loader](../../experiments/boundary-probe/README.md#microcode-loader-2026-12-07-r25)).
On the evening of 2026-12-07 the bare-metal run loaded `0x0a201211` on
the three processors it measures and timed every row on both revisions
([results](../../experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25),
[verdict](#mitigation-verdict-bare-metal)).
The proposal as written before the run:

Extend the [boundary probe](../../experiments/boundary-probe/README.md)
with paired rows, alternated within one run as for the capability check.
The verdict rests on the complete crossings; the single parts only
attribute the cost.

1. *Complete crossings, one paired row per policy.* A system-call round
   trip and an address-space round trip (A→B→A, two entries and two
   exits), each with the full policy: SRSO by safe RET (untraining on
   entry, safe return for the kernel's function returns) or by IBPB on
   entry with its return fill; VERW on every exit before `sysretq`; and,
   at each switch between spaces, IBPB with the return fill.
2. *Parts, for attribution.* VERW alone, the safe-RET path alone, IBPB on
   entry alone, and the switch barrier alone.
3. *Single operations.* IBPB (`wrmsr` to `PRED_CMD`), a `SPEC_CTRL` write
   (STIBP, SSBD), VERW, a 32-call return fill.

The probe should also make LFENCE dispatch-serializing as Linux does and
report the `DE_CFG` bit it read back, report the microcode revision it
ran on, and, on bare metal, whether an SBPB write is accepted. Run it in
the guest first, noting that Hyper-V may intercept the MSR writes, then
on bare metal from the USB stick. Without a firmware update, the
bare-metal VERW runs without its TSA effect. Proposed verdict: set the
sustained mean of each complete crossing against the 10 ns per-request
yardstick, state which crossings move from per request to per batch, and
give the smallest batch that keeps each under 1 % of a core.

### Mitigation verdict (guest)

Against the 10 ns yardstick (1 % of a 1 µs request), from the means of
six guest boots, each crossing against the unmitigated path that
alternated with it in the same run
([table](../../experiments/boundary-probe/README.md#mitigation-rows-in-the-guest-2026-12-07-r25)):

| Crossing | Before → after (mean) | Smallest batch at 10⁶ requests/s, before → after | Break-even rate per core after |
| --- | --- | --- | --- |
| System call, policy A (safe RET + VERW) | 20.7–30.7 → 42.4–59.1 ns | 3 → 5 (6 in one boot) | 169,000–236,000/s |
| System call, policy B (IBPB on entry + VERW) | 21.2–28.3 → 230–270 ns | 3 → 24–28 | 37,000–43,000/s |
| Address-space round trip, policy A + IBPB at each switch | 186–207 → 666–709 ns | 19–21 → 67–71 | 14,100–15,000/s |
| Address-space round trip, policy B as planned (IBPB on entry and at each switch) | 181–210 → 1,022–1,102 ns | 19–22 → 103–111 | 9,100–9,800/s |
| Address-space round trip, policy B reusing the entry IBPB (candidate) | 185–205 → 616–670 ns | 19–21 → 62–67 | 14,900–16,200/s |

- **No mitigated crossing fits on every request** at a million requests
  per second. Against the same path unmitigated, policy A moves the
  system call from a batch of three to five, and the address-space round
  trip from about twenty to about seventy. A separately implemented
  system call with a Rust dispatcher took 19.3–19.6 ns, a batch of two.
- **Policy A is the one to plan with.** Per system call it costs a fifth
  of policy B, and per round trip about two-thirds of policy B as
  planned, which pays four IBPBs per round trip against A's two.
  *Inference:* in a real kernel A's cost grows by about 4.4 ns for every
  kernel function return on the path, measured per return in ring 0,
  while B's grows with every branch predicted afresh after the IBPB.
- **Reusing B's entry IBPB at the switch is a candidate optimization.**
  It brings B's round trip down to 616–670 ns, close to A's. The run
  establishes only the saving; that the entry IBPB protects the switch as
  well as a separate one is a claim that needs its own evidence.
- **A service in another address space** is reachable on every request
  only below about 15,000 requests per second per core with policy A.
- **Open:** VERW with the TSA microcode, the native cost of the MSR
  writes (the bare-metal run gives it; whether Hyper-V executes them in
  the guest needs evidence of its own, such as an exit trace), the IBPB
  under microcode that extends it against Inception, and the bare-metal
  figures.

The verdict assumes hostile domains may follow each other on a core
without a cache flush, until the owner answers the threat-model question
below.

### Mitigation verdict (bare metal)

One bare-metal boot on 2026-12-07 timed every row first on the
firmware's microcode `0x0a201205` and then, after the probe loaded it,
on the TSA revision `0x0a201211`, each crossing against the unmitigated
path that alternated with it in the same run
([results](../../experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)).
Only the second revision closes TSA, so it gives the verdict:

| Crossing | Before → after (mean), `0x0a201211` | Smallest batch at 10⁶ requests/s, before → after | Break-even rate per core after | On `0x0a201205` (mean; batch) |
| --- | --- | --- | --- | --- |
| System call, policy A (safe RET + VERW) | 20.5 → 189.1 ns | 3 → 19 | 52,900/s | 44.0 ns; 5 |
| System call, policy B (IBPB on entry + VERW) | 21.1 → 408.0 ns | 3 → 41 | 24,500/s | 213.9 ns; 22 |
| Address-space round trip, policy A + IBPB at each switch | 160.5 → 984.5 ns | 17 → 99 | 10,200/s | 586.5 ns; 59 |
| Address-space round trip, policy B as planned | 162.1 → 1,348.5 ns | 17 → 135 | 7,400/s | 928.5 ns; 93 |
| Address-space round trip, policy B reusing the entry IBPB (candidate) | 160.5 → 921.8 ns | 17 → 93 | 10,800/s | 546.9 ns; 55 |

- **VERW with the TSA fix costs about 145 ns** (2.5 ns before the load).
  On every exit it is now the largest part of a policy-A system call:
  about 148 of the 168 ns that policy A adds. The run times the
  instruction; that it clears the TSA buffers is AMD's statement, which
  Linux relies on.
- **No mitigated crossing fits on every request.** A policy-A system
  call needs a batch of about twenty requests at a million requests per
  second, about four times the guest's estimate, and a policy-A round trip to
  a service in another address space about a hundred: one such round
  trip costs about as much as a whole 1 µs request. A service in another
  address space is reachable on every request only below about 10,000
  requests per second per core.
- **Policy A stays the one to plan with**: less than half of policy B
  per system call, and about three-quarters of B as planned per round
  trip.
- **The new microcode also extends IBPB.** It accepts SBPB, which by
  Linux v7.3's test means the IBPB extension against Inception;
  `0x0a201205` refuses it. IBPB alone rose by 9 ns, and inside a
  crossing by about 42–49 ns per barrier (*inference:* branches
  predicted afresh after it).
- **The guest overstated the address-space round trip** on the old
  microcode (586.5 ns here against 666–709 ns), and its MSR writes cost
  8–16 ns more than natively. Where a bare-metal figure exists, it
  replaces the guest's.
- **Open:** one boot only, with phase 2 after phase 1 in the same boot,
  and a real kernel's paths have more returns and branches than the
  probe's.

The verdict assumes hostile domains may follow each other on a core
without a cache flush, until the owner answers the threat-model question
below.

### Threat-model question for the synthesis

Are cache and timing channels between walled apps inside the threat
model, both between cores and between domains that follow each other on
one core? *For:* the L3 and the memory controller are shared by all
eight cores, and a hostile app could learn the secret-dependent memory
accesses of another, as cross-core Prime+Probe did against GnuPG; with
SMT off, one domain still inherits the L1 and L2 state of the one before
it on the same core, which the required barriers do not clear. *Against:*
closing the cross-core channel needs L3 colouring or allocation masks,
both unverified on this CPU, gives up large pages for colouring, and
leaves memory bandwidth shared; closing the same-core channel needs a
cache flush padded to its worst case at every switch between hostile
domains; on a single-user workstation the user's own apps rarely hold
such secrets. Until the owner answers, the switch costs above assume
that hostile domains may follow each other on a core without a cache
flush. This is an owner question below, not a decision.

## Questions left to R05–R10

- **R05 Singularity:** answered in
  [Singularity guarantees](../isolation/singularity.md#where-each-guarantee-comes-from)
  and [trusted base](../isolation/singularity.md#trusted-base-and-what-it-leaves-open).
  Isolation rested on install-time verification, sealed processes and
  channel contracts; applications could not use unsafe code or FFI, and DMA
  stayed unprotected.
- **R06 seL4:** answered in
  [seL4 proofs](../isolation/sel4.md#what-the-proofs-establish),
  [revocation and reuse](../isolation/sel4.md#capabilities-delegation-revocation-and-reuse)
  and [the verified boundary](../isolation/sel4.md#outside-the-verified-boundary).
  Integrity and authority confinement are proved for the non-hypervisor
  AArch32, AArch64 and RISCV64 configurations; x86-64 has only C-level
  functional correctness.
- **R07 Theseus:** answered in
  [Theseus replacement state and references](../isolation/research.md#state-and-references-required-for-component-replacement).
- **R08 RedLeaf:** answered in
  [RedLeaf reclamation and in-flight recovery](../isolation/research.md#drivers-dma-domain-reclamation-and-in-flight-recovery)
  and [revocation bearing](../isolation/application.md#bearing-on-the-revocation-model).
- **R09 CHERI:** answered in
  [CHERI guarantees](../isolation/cheri.md#guarantees-and-where-they-come-from),
  [revocation and temporal safety](../isolation/cheri.md#revocation-and-temporal-safety)
  and the [hardware memory tagging map entry](../isolation/cheri.md#hardware-memory-tagging-map-entry).
- **R10 Asterinas:** answered in
  [Asterinas invariants and TCB size](../isolation/research.md#asterinas-r10)
  and [Linux Rust CVEs](../isolation/research.md#rust-cves-in-linux).

## Should the threat model widen?

Collect evidence for and against widening the model to malicious devices,
firmware or the build chain. One candidate keeps a host OS or hypervisor in
the trusted base while Tembrafo reuses devices. For the GPU alone, that base
would include firmware such as the 60.7 MiB GSP set on tinygrad's path. It
would also include closed driver files such as the four stock-driver files,
totalling 293.0 MiB, that one local Vulkan dispatch loaded.
[Driver size evidence](../gpu/research.md#how-much-driver-does-one-operation-need)
A suggested revisit point is when Tembrafo plans to own a physical device
natively or accept hot-plugged peripherals. Changing the model would be a
new decision-log entry. [Open question](../../synthesis.md#open-architectural-questions)

## First experiment (proposed)

Measure the marginal harm of a hint interface. Compare an honest neighbour's
outcome next to three clients under the same budgets: an honest client, a
client that lies through hints, and a client that sends no hints but floods
the shared resource. Run each with and without a mitigation such as
per-client normalisation. The suggested target is I13 cost inflation in a
deterministic memory-pool replay, where touching pages to stay recent is the
flooding analogue. The alternatives are I16 placement lies in the
[storage replay](../ssd-storage/application.md#first-experiment), or a
variant of the timed shared-device run in the [handoff](../../handoff.md).

## Leads to verify

These came from memory and quick searches. Check each against a primary
source before it enters a note.

- *Verified 2026-12-07:* Ge et al., time protection, EuroSys 2019;
  LeftoverLocals, CVE-2023-4969, with NVIDIA not affected
  ([findings](research.md)).
- Thunderclap, NDSS 2019. Markuze et al., IOMMU protection, ASPLOS 2016.
  Linux strict and lazy IOMMU invalidation, rIOMMU, DAMN.
- Hardy, "The Confused Deputy", 1988. Capsicum, USENIX Security 2010.
  Fuchsia and WASI capability documentation. Caretaker pattern (Redell 1974;
  Miller 2006). `cap-std`.
- EROS Trusted Window System, USENIX Security 2004. Qubes GUI architecture.
  Roesner et al., "User-Driven Access Control", S&P 2012. xdg-desktop-portal.
- Dominant Resource Fairness, NSDI 2011. Resource containers, OSDI 1999.
  Lottery-scheduling currencies.
- HiStar (OSDI 2006), Flume (SOSP 2007), RLBox (USENIX Security 2020), ERIM
  (USENIX Security 2019).
- Atmosphere, SOSP 2025: its person-year figure describes that project only.
- Biggs, Lee and Heiser, "The Jury Is In", APSys 2018.
- USEC and JANUS (OSDI 2026): uncertain, verify carefully.
- xz backdoor, CVE-2024-3094. TUF, CCS 2010.
- Sandlock (arXiv 2605.26298) and the ASPLOS 2026 Agentic OS workshop:
  preliminary sources for the agents case study.

## Open owner questions

- *Answered 2026-12-08, about 07:35:* whether to re-run the bare-metal
  boot after the review of 2026-12-08, whose twelve findings all hold
  and whose fixes 1–6 change the probe, so the program on the stick no
  longer matches the source. The owner was shown that summary (marked
  by the orchestration session as not checked by it), the statement
  that none of the six faults occurred in the evening run (an inference
  from the report, not a re-measurement), and that a copy of the
  measured program is kept with its checksum. Options: A, no re-run:
  the evening figures stay tied to the measured program (`.text`
  `c262e752…`, file SHA-256 `440387e7…`), and the fixed program is
  marked guest-tested only; B, a re-run on bare metal with the fixed
  program. The orchestration session recommended A now and B at the
  next natural restart, since every bare-metal figure rests on one
  boot; that second boot is its suggestion only and still needs the
  owner's word. The owner's word, as relayed by the orchestration
  session: "A". So there is no re-run now
  ([bare-metal results](../../experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)).
- *Answered 2026-12-07, about 20:40:* whether the price of walls on bare
  metal changes the
  [two-paths decision](../../decision-log.md#2026-12-03---two-application-paths-hardware-walls-first).
  The owner was shown three options (A: keep the decision and measure
  the crossing rates next; B: change it now; C: something else), the
  bare-metal figures (a system call about 20 → 189 ns, a call into
  another app about 160 → 985 ns, VERW 2.5 → 145 ns, 44 and 587 ns on the
  old microcode) and the orchestration session's recommendation of A,
  with its notes that the figures come from one boot and that the
  ratios compare against no protection at all. The owner's words, as
  relayed by the orchestration session: "A. But how to measure? I have
  the meridian game, which would be interesting. It is also doing a lot
  of GPU calls. Another interesting application is running a compiler,
  or a complete build. I suppose that uses the SSD a lot." So the
  decision of 2026-12-03 stands unchanged, the crossing rates are the
  next measurement, on the Meridian game (the OML engine with the
  spaceship bundle) and a compiler run or complete build. No
  decision-log entry
  ([verdict](#mitigation-verdict-bare-metal),
  [next step](../../handoff.md#next-step)).
- Whether cache and timing channels between walled apps are inside the
  threat model, between cores and between domains that follow each other
  on one core ([question](#threat-model-question-for-the-synthesis)). Not
  urgent: it decides whether Tembrafo must partition the L3 or flush
  caches at a switch.
- *Answered 2026-12-07 15:10:* how the probe's bare-metal run gets the
  TSA microcode `0x0a201211`. Of three options (the probe loads it
  itself from the linux-firmware file, as Linux did on this machine, and
  times every row before and after, lasting until the next reset; a
  BIOS update, permanent; or a run as is, with VERW timed without its
  effect), the owner answered "A": the probe loads it itself, for that
  boot only. The orchestration session set three conditions with it.
  The file comes from the Ubuntu image already on the stick, with its
  SHA-256 in the probe's README; if it is not there, a download is a
  separate question to the owner. The probe loads it on every core it
  uses, reads the revision back on each, and refuses to measure if the
  cores differ or the load did not take, reporting the revision before
  and after on each core. The notes say that the guest can test only the
  file parsing and the refusal path, and that the real load is first
  exercised on the workstation. The answer approves neither the
  bare-metal boot itself, which still needs the owner's word and the
  orchestration session's all-clear, nor a BIOS update
  ([why](#what-a-kernel-must-add-between-hostile-applications)).
  *Status, 2026-12-07:* the file was on the stick, so no download was
  needed; loader written, reviewed and guest-tested
  ([loader](../../experiments/boundary-probe/README.md#microcode-loader-2026-12-07-r25)).
  On the evening of 2026-12-07 the owner booted it on the workstation,
  and the load took on all three measured processors
  ([results](../../experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)).
- Which target the first experiment uses. The memory-pool replay is
  suggested.
- Which deep angle leads the experiment after that. DMA invalidation before
  buffer reuse is suggested, because it extends the revocation model.
- Whether AI agents get their own backlog ID once peer-reviewed sources
  exist. Not yet, for now.
