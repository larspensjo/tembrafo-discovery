# Security against hostile applications

Status: questions framed 2026-11-30; no literature verified yet for the five
deep security angles (every system under [Questions left to R05–R10](#questions-left-to-r05r10)
now links to verified findings). This note holds the scope, questions and
leads for the first security session. Findings go in `research.md` once
their sources are checked.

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

- Ge et al., time protection, EuroSys 2019. LeftoverLocals, CVE-2023-4969, and
  whether NVIDIA was affected.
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

- Which target the first experiment uses. The memory-pool replay is
  suggested.
- Which deep angle leads the experiment after that. DMA invalidation before
  buffer reuse is suggested, because it extends the revocation model.
- Whether AI agents get their own backlog ID once peer-reviewed sources
  exist. Not yet, for now.
