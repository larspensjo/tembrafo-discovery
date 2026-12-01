# Plan.SecurityResearch: security against hostile applications

Status: proposed plan, 2026-11-30. Ephemeral: durable documents must not cite
this plan or its phase numbers. They name behaviors and link topic notes,
backlog IDs and synthesis sections instead.

## Goal

The owner asked how Tembrafo handles security against malicious entities, whether
the project already has security research ideas, and for more angles worth
investigating. This plan describes a **literature research session**. It covers
reading, verifying sources, framing candidates and updating notes. It does not
include implementation or running experiments. When the session is done the
repository contains:

1. A new topic `research/security/` with `research.md` (published findings
   cited to primary sources) and `application.md` (Tembrafo candidates and
   open questions that link to those findings).
2. New backlog entries (R25+ and I17+) for angles that lack an ID, plus links
   from existing IDs (I04, I06, I10, I13, I14, I15, I16, R02, R05–R10) where
   the angles overlap. Overlapping angles are not given duplicate IDs.
3. A synthesis section on the two main conflicts: (a) sharing hardware
   (caches, zero-copy, a shared GPU) versus leaking through it, and
   (b) trusting application hints versus applications that lie.
4. A new row in the synthesis table "Open architectural questions": should
   the threat model widen to malicious devices, firmware or the build chain?
   The row gives evidence for each side and does not answer the question.
5. An updated `handoff.md` with one concrete next question, and links from
   `research-backlog.md`.
6. A proposed first experiment in `application.md`. It is described only, not
   built.

## Inputs and conventions this plan follows

- [AGENTS.md](../AGENTS.md):
  - Evaluate each concept on its own merits before combining it with others.
    Record the problem, the mechanism, what the research demonstrated, its
    assumptions, limitations, trade-offs and open questions, and later adoption
    or maintenance outcomes.
  - Examine how modern hardware and Rust change the trade-offs. Claims about
    effort saved by AI assistance are hypotheses.
  - Cite original sources. Keep published findings, local measurements,
    proposed adaptations and hypotheses distinct. Keep notes concise.
- [Research workflow](../research-workflow.md): `research.md` holds findings,
  `application.md` holds candidates, the synthesis holds the argument, and the
  decision log holds outcomes only.
- [Decision log](../decision-log.md): append-only. The working assumption
  "Threat model: hostile applications, faulty drivers" is in force. It treats
  applications as potentially hostile, drivers as potentially faulty (not
  malicious), and the kernel and device firmware as provisionally trusted.
  Malicious devices, malicious firmware and a compromised build chain are out
  of scope. **This session adds no decision-log entry and edits none.**
- Epistemic labels from [Seed §2](../sources/OS-Research-Seed.md#epistemic-status):
  Research finding, Proposed adaptation, Original hypothesis, Experimentally
  validated, Accepted decision. This session produces no "Experimentally
  validated" or "Accepted decision" content.
- Style precedent: [Exokernel research note](../research/exokernel/research.md).
  It uses section-level citations (`[Author (year), §§x][ref]`), reference-style
  links collected at the bottom, and states the hardware and conditions behind
  each result.
- Workstation scope: the [decision log](../decision-log.md) records an
  interactive workstation, foreground latency under background load, native
  programs first, and experiments on Windows and in a VM. The dev PC is listed
  in the [lab inventory](../environment.md) (Ryzen 7 5800X3D, RTX 3070 Ti,
  Windows 11 Home).

### Scope rule (owner decision, Scope A)

Give **every** angle a short map entry in `research.md`. Go deep, with closer
reading, candidates and experiment proposals, **only** on the five angles
inside the current threat model:

1. Hints that cross budgets, and applications that lie in them.
2. Leaks through shared hardware (CPU and GPU).
3. DMA isolation for queues owned by applications and for buffer reuse.
4. Capabilities: delegation, attenuation and revocation. AI agents appear as
   a case study.
5. User intent as permission, and the trusted path.

Widening the threat model is recorded as an open question with evidence. It is
not decided here.

### What this session leaves to R05–R10

This session does not start those isolation leads, and it does not answer
"language isolation, hardware isolation or both?". The topic notes cite them
only as pointers. `application.md` gets a short subsection listing the
questions that remain with each lead:

- **R05 Singularity**: which isolation guarantees come from language
  restrictions and channel contracts, and how they behave with unsafe code and
  FFI.
- **R06 seL4**: what the integrity and confidentiality proofs establish for
  capability authority. Also the cost of revoking through the capability
  derivation tree, and what lies outside the verified boundary. The
  time-protection work is covered here only as a side-channel mechanism (R25).
- **R07 Theseus**: which state and references must be accounted for before a
  component can be replaced.
- **R08 RedLeaf**: recovery with requests in flight, and reclaiming memory
  after a domain fails.
- **R09 CHERI**: hardware capability bounds and temporal safety or
  revocation, such as sweeping revocation. This session mentions memory
  tagging (Apple MIE, x86 ChkTag) only at map level and links it to R09.
- **R10 Asterinas**: the size of the unsafe framework and the hardware
  invariants it enforces. The first Rust CVE in Linux appears at map level as
  evidence for R10's question about unsafe boundaries.

## Rules for sources and verification (all phases)

- **Treat the brief's facts as leads.** The design brief compiled them from
  memory and quick web searches. Each one must be checked against a primary
  source before it enters a note: the paper (DOI, publisher or authors' PDF),
  a specification, a CVE record together with the vendor advisory, or official
  project documentation. News articles and blogs may only help find the
  primary source. A vendor announcement is primary only for the vendor's own
  claims, and the note labels it as a vendor claim.
- **If a claim cannot be verified, leave it out.** Do not soften it into a
  hedged version. List omitted leads in the phase's commit body so the owner
  can see them.
- **Label preprints and workshop papers** as not peer reviewed, or as
  preliminary.
- **Cite at section level** where the source allows: §, table or figure. For
  every quantitative result, record the hardware, workload and baseline the
  source reports, as the Exokernel note does.
- **Record adoption outcomes** where sources document them. Examples:
  Capsicum in FreeBSD, RLBox in Firefox, Linux core scheduling, and whether the
  seL4 time-protection work was adopted.
- **Label `application.md` content.** Every candidate paragraph opens with a
  bold label (`**Proposed adaptation.**` or `**Original hypothesis.**`). The
  per-angle protected properties are labelled hypotheses.
- **Mark effort claims as hypotheses.** Any statement about AI assistance
  lowering verification or implementation effort is a hypothesis. This
  includes the Atmosphere person-year figure, which is a published finding
  about that project only.

### Leads from the brief that must be verified

| Lead | Check | Note for the executor |
| --- | --- | --- |
| Ge et al., time protection, EuroSys 2019 | Venue, authors, mechanisms (cache colouring, flushing on domain switch), measured overheads and platform | Deep dive 2 |
| LeftoverLocals, CVE-2023-4969 (2024) | CVE record, affected vendors, whether NVIDIA GPUs were affected, vendor mitigations | Deep dive 2. Confirm before writing anything about the RTX 3070 Ti |
| Thunderclap, NDSS 2019 | Authors, the attack via shared IOMMU mappings and sub-page data, affected OSes, vendor responses | Deep dive 3 for the in-model DMA mechanisms. Map level for malicious peripherals |
| Markuze et al., ASPLOS 2016, IOMMU protection | Title, the claim about deferred invalidation and the protection window, measured overhead | Deep dive 3 |
| Hardy 1988, "The Confused Deputy" | Venue (Operating Systems Review), the example | Deep dive 4 |
| Capsicum | Watson et al., USENIX Security 2010; adoption in FreeBSD | Deep dive 4 |
| Fuchsia component capabilities, WASI | Official documentation pages and the current state of capability routing | Deep dive 4. Documentation, not papers |
| Sandlock, arXiv 2605.26298 | That the ID and title match, and the authors. Preprint label | Agents case study only |
| ASPLOS 2026 Agentic OS workshop | That the workshop exists, and which papers are relevant | Case study only. Preliminary |
| EROS Trusted Window System | Shapiro et al., USENIX Security 2004 (confirm) | Deep dive 5 |
| Qubes GUI isolation | Official Qubes architecture documentation | Deep dive 5 |
| Apple MIE with EMTE on A19/M5 | Apple Security Research publication. Vendor claim | Map level, linked to R09 |
| x86 ChkTag, announced October 2025, no silicon yet | Announcement by the x86 Ecosystem Advisory Group or Intel/AMD. Silicon status as of the session date | Map level, linked to R09. Recheck "no silicon yet" |
| CVE-2025-68260, Rust Binder race in an unsafe block | CVE record and kernel commit. Whether it is "first" depends on the source's wording | Map level, linked to R10. Quote the source's framing instead of asserting "first" |
| Atmosphere, SOSP 2025, doi 10.1145/3731569.3764821 | DOI resolves. Rust+Verus. The source and context of the ~2 person-years figure | Map level, linked to R06 and I14 |
| Biggs, Lee, Heiser, "The Jury Is In", APSys 2018 | The CVE classification method and its result | Map level, linked to R05–R10 |
| HiStar (OSDI 2006), Flume (SOSP 2007) | Venues and main results | Map level |
| RLBox and Wasm in Firefox; Intel MPK and ERIM | RLBox at USENIX Security 2020 and the Firefox deployment; ERIM at USENIX Security 2019 | Map level |
| OSDI 2026 USEC mandatory access control, deployed on 8M endpoints; JANUS secure containers | That both papers exist, their venue and the deployment claim | Map level. Verify carefully: the brief marks these as uncertain |
| xz backdoor 2024 (CVE-2024-3094), TUF | CVE record. TUF paper (Samuel et al., CCS 2010) or the specification | Map level, evidence on widening the threat model |
| Cao et al. 1994 allocator design | That the allocator was built so that bad local choices hurt only the chooser. Section reference | Already cited in [research/exokernel/research.md](../research/exokernel/research.md#related-research-on-caching-and-reclamation). Reuse that reference |

Other leads the executor may pursue. These are suggestions to verify, not facts:

- **Deep dive 1:** Dominant Resource Fairness (Ghodsi et al., NSDI 2011)
  treats strategy-proofness explicitly. Resource containers (Banga et al.,
  OSDI 1999) cover accounting. Lottery-scheduling ticket currencies
  (Waldspurger) are another lead.
- **Deep dive 3:** Linux IOMMU strict and lazy invalidation documentation,
  rIOMMU (ASPLOS 2015), DAMN (ASPLOS 2018), and PCIe ATS.
- **Deep dive 2:** Spectre and Meltdown (primary papers), Linux core
  scheduling documentation, AMD security bulletins for Zen 3, and GPU side
  channels (e.g. Naghibijouybari et al., CCS 2018).
- **Deep dive 4:** KeyKOS/EROS, the caretaker pattern for revocation
  (Redell 1974; Miller 2006 thesis), and `cap-std` for Rust.
- **Deep dive 5:** Roesner et al., "User-Driven Access Control" (S&P 2012),
  xdg-desktop-portal (Flatpak), and the Android photo picker.

Cap each deep dive at roughly 6–10 primary sources. More sources would make
the notes harder to keep concise.

## Proposed backlog ID allocation

Use the next free IDs, assigned in order of first appearance. These IDs are
proposed: if verification drops an entry, renumber the later ones before that
phase's commit so the sequence has no gaps. Once committed, an ID is permanent.

| ID | Kind | Name | Question to investigate | Angle |
| --- | --- | --- | --- | --- |
| R25 | Lead | seL4 time protection | Which shared-hardware channels can an OS close by partitioning and flushing, and what does it cost on switch? | Deep dive 2 |
| R26 | Lead | GPU leftover memory (LeftoverLocals) | What must a GPU driver or OS clear or partition between clients, and who can enforce it? | Deep dive 2 |
| R27 | Lead | IOMMU DMA protection (Thunderclap; Markuze et al.) | What does page-granular IOMMU protection guarantee with shared mappings and deferred invalidation? | Deep dive 3, plus evidence on widening |
| R28 | Lead | Capsicum and capability OS interfaces (Fuchsia, WASI) | How do deployed capability interfaces handle delegation, attenuation and revocation, and what did adopting them cost? | Deep dive 4, links to I06 |
| R29 | Lead | Trusted path and powerbox (EROS TWS, Qubes GUI) | How can user actions grant scoped authority over files, the screen, input and the clipboard without ambient permissions? | Deep dive 5 |
| R30 | Lead | Information flow control (HiStar, Flume) | What does label-based flow control prevent that capabilities alone do not, and at what cost? | Map |
| R31 | Lead | In-process sandboxing (RLBox, ERIM/MPK) | What isolation does a library sandbox give inside one address space, and what did deployment require? | Map, links to R05/R10 |
| R32 | Lead | Supply chain and boot integrity (TUF, xz backdoor) | Which update and build-chain attacks does a signed-metadata framework stop, and what remains? | Map, evidence on widening |
| I17 | Idea | Hints that cross budgets | Which application hints influence decisions across budgets, and can the system bound the harm a lying client causes to no more than what flooding alone could cause? | Deep dive 1, links to I01, I10, I13, I16 |
| I18 | Idea | User intent as authority | Can trusted UI turn a user's action into a scoped, revocable grant that Tembrafo's apps and agents receive? | Deep dive 5, links to I06 |
| I19 | Idea | Isolating shared hardware under a latency target | Which side-channel mitigations can a workstation afford while it keeps foreground latency? | Deep dive 2 / conflict (a) |

No new ID is planned for the following:

- **Apps owning DMA directly:** covered by I04, R02, I15 and the revocation
  experiment. I04 gets a link to the new section.
- **Capabilities:** I06 is extended with a link.
- **AI agents:** treated as a case study under I06 and I18.
- **Hardware memory tagging:** belongs to R09.
- **Verification cost:** belongs to R06 and I14.
- **Microkernel CVE evidence:** linked from R05–R10.
- **USEC and JANUS:** map entries only. If the owner wants them tracked,
  propose an R ID.

## Phases

Run every command from `c:\Users\larsp\src\my-os-research` in PowerShell.
Each phase ends with one commit. The headline is
`Plan.SecurityResearch P<n>: <summary>` and the trailer is
`Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. The commit body
lists any leads that were omitted because they could not be verified.

The [common checks](#common-checks) run in every phase. The phase-specific
checks are additional.

### P1 — Map of security angles and backlog entries

The smallest complete slice: the topic exists, every angle has a verified map
entry, and the backlog links to it.

- Create `research/security/research.md` with:
  - **Scope.** Two or three sentences restating the threat model by linking
    to the decision-log entry, without paraphrasing it as a decision. It also
    states which properties the note considers: confidentiality, integrity and
    availability between one user's applications, consistent with the
    decision log's single-user workstation scope.
  - **Map of angles.** One short entry per angle, at most about four lines:
    problem, mechanism, the main demonstrated result with its conditions, the
    main limitation, adoption where documented, and the backlog ID. The
    entries are: isolation foundations and evidence (microkernel CVE study,
    Rust CVE in Linux, Atmosphere, hardware memory tagging); in-process
    sandboxing; information flow control; mandatory access control and secure
    containers (USEC, JANUS); capabilities; DoS and resource accounting;
    leaks through shared hardware; DMA and IOMMU; trusted path; AI agents as
    principals; supply chain and boot; malicious devices and firmware.
  - Mark each entry as in-model (deep dive follows) or out-of-model
    (evidence for the widening question).
  - A sources list in reference-link style.
- **Seed §9 coverage check.** Every gap the seed names must map to an entry:
  side channels, DMA, denial of service, malicious binaries, and unsafe
  code/FFI ([Seed §4 R05](../sources/OS-Research-Seed.md#r05--singularity-software-isolated-processes),
  [Seed §9](../sources/OS-Research-Seed.md#9-cross-topic-synthesis-relationships-worth-investigating)).
- **`research-backlog.md`:**
  - Add rows R25–R32 and I17–I19 using the table above. The "Starting point"
    column links to the relevant map entry for now.
  - Update the starting points of I06 and R05–R10 so they also link to the
    security map, without removing their existing seed links.
- Commit this plan file in the same commit.

**Verification**

- Common checks.
- Every row of the leads table that is used in P1 is either cited in
  `research.md` or listed as omitted in the commit body.
- `Select-String -Path research-backlog.md -Pattern '^\| (R2[5-9]|R3[0-2]|I1[7-9]) \|'`
  returns exactly one row per allocated ID.
- Every new backlog ID appears in `research/security/research.md`:
  `Select-String -Path research\security\research.md -Pattern 'R25|R26|R27|R28|R29|R30|R31|R32|I17|I18|I19'`.

Commit: `Plan.SecurityResearch P1: map security angles and add backlog entries`

### P2 — Deep dive 1: hints that cross budgets, and clients that lie

This is the project's core idea seen from the security side. It is first
because it delivers conflict (b) and the experiment proposal.

- **`research.md`:** add a section on strategic clients and hint trust.
  - Cite Cao et al.'s allocator as prior art (reuse the existing reference).
    Bad local choices hurt only the chooser within its cache share, but the
    two-reader test showed harm to the neighbour through disk contention
    ([existing finding](../research/exokernel/research.md#related-research-on-caching-and-reclamation)).
  - Add verified sources on strategy-proof allocation and resource accounting.
- **`application.md`:** create it.
  - **Intro.** Link the findings.
  - **Protected-properties table.** One row per deep-dive angle, with C/I/A
    columns, labelled as hypotheses. Fill only this angle's row now. Add each
    later row in its own phase, so the committed file has no placeholder rows.
  - **Hint classification.** Classify each existing hint by whether it
    influences decisions **only within the client's own budget** or **across
    budgets**:
    - I01 reuse and one-pass hints in the cache replay: within budget. The
      replay's reversed-hints row only hurts the liar
      ([replay](../experiments/cache-replay/README.md)).
    - I13 regeneration cost and reclaimability: across budgets if the
      allocator compares costs between clients.
    - I16 lifetime placement on a shared SSD: across budgets through cleaning
      cost on shared segments.
    - I10 intent declarations: across budgets by construction.
    - Note whether each harm affects availability only or also integrity.
  - **Candidates.** Each opens with a bold label. Examples:
    - Normalising hints within a client's own budget, which turns a
      cross-budget hint into a within-budget one.
    - Charging the declarer for the consequences of its hint.
    - Auditing claims against observed behaviour.
  - **Rust and modern hardware.** What changes, if anything.
  - **First experiment (proposed, not built).** It targets a cross-budget hint
    and measures the **marginal harm of the hint interface**. It compares the
    honest neighbour's outcome under three clients:
    1. An honest client.
    2. A client that lies through hints.
    3. A hostile client that sends no hints and simply floods the shared
       resource.

    Each runs under the same budgets, with and without the candidate
    mitigation (e.g. per-client normalisation).
  - **Experiment parameters.** State the question, backlog IDs (I17, plus I13
    or I16), workload, metrics, measurement conditions, expected limits and
    the result that would change a candidate. The default target is in
    [Open Questions](#open-questions) (Q1).
  - **Variant.** If the owner prefers it, frame the experiment instead as a
    variant of [handoff step 2](../handoff.md#recommended-next-steps), the
    timed shared-device run.
- **`synthesis.md`:** add a section "Trusting application hints from clients
  that may lie" (conflict b).
  - Link [Application knowledge and shared budgets](../synthesis.md#application-knowledge-and-shared-budgets)
    and [Reclamation latency and regeneration cost](../synthesis.md#reclamation-latency-and-regeneration-cost).
  - State the within-budget and cross-budget distinction, Cao as prior art,
    the flooding baseline, and what would favour or reject cost hints.
  - Mark the recommendation **Proposed**.
- **Cross-links:**
  - Add a one-line link from the open-questions paragraph in
    [research/exokernel/application.md](../research/exokernel/application.md#reclaimable-memory-and-regeneration-cost)
    ("stale or inflated estimates") to the new section.
  - Backlog: add links from I13 and I17 to the application section.

**Verification**

- Common checks.
- The experiment proposal names all of: question, IDs, the three client
  conditions, the mitigation variable, metrics for the honest neighbour, the
  measurement platform (Windows Python replay or a timed run, per Q1), and
  limits.
- No `experiments/` directory is created:
  `git status --porcelain experiments` shows nothing.

**Human review recommended:** the owner should review the hint classification
and the experiment framing before anyone builds it.

Commit: `Plan.SecurityResearch P2: hint trust across budgets and a proposed experiment`

### P3 — Deep dive 3: DMA isolation for app-owned queues and buffer reuse, and the threat-model row

- **`research.md`:** add a section on IOMMU protection limits. Cover what the
  verified sources report on:
  - page granularity and co-locating sub-page data in one mapping;
  - shared mappings;
  - deferred (lazy) and strict IOTLB invalidation, with the window during
    which a device still has access after unmap;
  - the measured costs of strict modes.

  Keep findings on malicious peripherals (Thunderclap's hardware attacker) to
  the map entry. The deep dive covers mechanisms that a **hostile application
  driving a legitimately assigned device** can exploit.
- **`application.md`:** add a section and a protected-properties row.
  Tembrafo's own candidates give hostile applications DMA reach. Connect each
  of them:
  - queues assigned to applications (R02;
    [device-queue candidate](../research/exokernel/application.md#candidates-for-modern-evaluation));
  - zero-copy transfer (I04);
  - recycling device buffers
    ([revocation model](../experiments/revocation/README.md)), where "trusted
    completion before reuse" also needs **IOTLB invalidation before reuse**;
  - GPU submission across clients
    ([GPU driver table](../research/gpu/research.md#how-much-driver-does-one-operation-need)).

  Candidates are labelled. Include the Rust angle: a type can express
  "unmapped and invalidated" as a state, but only the runtime can supply the
  evidence for it. Link I13 and I15.
- **`synthesis.md`:** add a row to
  [Open architectural questions](../synthesis.md#open-architectural-questions):
  "Should the threat model widen to malicious devices, firmware or the build
  chain?"
  - Its "Evidence needed" cell cites R27, R32, I15 and handoff step 3.
  - Add a short synthesis section that holds the argument:
    - Evidence for widening, and evidence against it at this stage.
    - The candidate **"host OS or hypervisor in the trusted base when devices
      are reused"**. Cite the GPU firmware and closed-driver size measurements
      already in [research/gpu/research.md](../research/gpu/research.md#how-much-driver-does-one-operation-need):
      the 60.7 MiB GSP firmware set and the 293.0 MiB driver-file subtotal.
    - A **proposed revisit condition for the owner**, worded as a proposal,
      not as an edit to the log. For example: revisit when Tembrafo is
      expected to own physical devices natively rather than through a host,
      or when it plans to accept hot-plugged external peripherals.
    - A statement that any change would be a new decision-log entry
      superseding the threat-model entry.
- **Cross-links:**
  - Add a one-line pointer in
    [experiments/revocation/README.md](../experiments/revocation/README.md)
    to the DMA section. Keep it to a link. Do not change the recorded results.
  - Backlog: add links from I04, R02 and R27.

**Verification**

- Common checks.
- `git diff --exit-code -- decision-log.md` exits 0.
- The new open-question row has both columns filled, and every ID in it
  exists in the backlog.
- The revisit condition is worded as a proposal. Grep the new section for
  "proposed" and confirm by reading it.

**Human review recommended:** the owner should read the widening argument.
The decision to widen is the owner's alone.

Commit: `Plan.SecurityResearch P3: DMA isolation for app-owned devices and the threat-model question`

### P4 — Deep dive 2: leaks through shared hardware (CPU and GPU), and conflict (a)

- **`research.md`:**
  - Add the time-protection mechanisms and their measured overheads, with
    platform.
  - Add the transient-execution background, kept brief and limited to primary
    papers.
  - Add SMT sharing and core scheduling where documented.
  - Add GPU leftover memory: LeftoverLocals, the affected vendors as the CVE
    and advisories state them, and the mitigations. Do not claim anything
    about the RTX 3070 Ti beyond what the advisories state.
- **`application.md`:**
  - A section with candidates, and the protected-properties row. Mostly
    confidentiality; availability where mitigation cost delays the
    foreground.
  - Note what the 5800X3D's large shared L3 and Windows-first experiments
    imply for which mitigations can be observed. Bare-metal Linux is deferred
    by the decision log.
- **`synthesis.md`:** add a section "Sharing hardware versus leaking through
  it" (conflict a).
  - Cover shared caches, zero-copy (from P3), and a shared GPU (link
    [GPU ownership and task placement](../synthesis.md#gpu-ownership-and-task-placement)).
  - Include the **cost of side-channel mitigations to foreground latency**:
    cache colouring or flushing as in time protection, disabling SMT, and
    scrubbing GPU local memory. Note which costs could be measured on the dev
    PC and under what constraints, e.g. SMT is toggled in firmware setup, and
    colouring is unavailable to a Windows user process.
  - This is a proposed measurement, not a result. Recommendation marked
    **Proposed**.
- **Cross-links:** add a one-line link from
  [research/gpu/research.md](../research/gpu/research.md#how-much-driver-does-one-operation-need)
  ("Several clients" row or the paragraph after it) to the GPU isolation
  findings. Backlog: links from R25, R26 and I19.

**Verification**

- Common checks.
- Each overhead figure carries its platform and baseline from the source.
- No sentence states a measured cost on the dev PC. Grep the new text for
  "measured" and "on the dev" and read each hit.

Commit: `Plan.SecurityResearch P4: shared-hardware leaks and the cost of isolating them`

### P5 — Deep dive 4: capabilities (delegation, attenuation, revocation), with agents as a case study

- **`research.md`:** add a capabilities section.
  - The confused deputy as motivation.
  - Capsicum, including its FreeBSD adoption and its limits.
  - Fuchsia component capability routing and WASI as deployed or documented
    interfaces.
  - Revocation patterns: the caretaker or forwarder, and object or handle
    revocation, as verified.
  - Explicit pointers, rather than content, to R06 and R09 for verified
    kernel-capability and hardware-capability revocation.
- **`application.md`:** add a section and the protected-properties row.
  - Connect to Exokernel secure bindings
    ([mechanism](../research/exokernel/research.md#problem-and-mechanism)) and
    to [Resource validity under revocation](../synthesis.md#resource-validity-under-revocation).
  - Show how Rust ownership compares with a capability that can be delegated
    and revoked. Label this as a hypothesis.
  - **Case study: AI agents as semi-trusted principals.** Prompt injection
    turns an agent into a confused deputy. OS sandboxes for coding agents are
    an example. Use the verified preprint or workshop sources with
    preliminary labels and draw no conclusions from them.
  - Add the subsection **"Questions left to R05–R10"** with the list in this
    plan, reworded for the note.
- **`synthesis.md`:** add one or two sentences with a link to the
  revocation section, connecting delegated authority to the existing
  validity-under-revocation argument. Do not restructure it.
- **Backlog:** I06 and R28 link to the new application section.

**Verification**

- Common checks.
- The R05–R10 subsection names all six leads.
- No R05–R10 question is answered in the notes. Read the section to confirm
  it gives pointers, not findings.
- Every agent source carries a preprint or workshop label.

Commit: `Plan.SecurityResearch P5: capabilities, delegation and revocation`

### P6 — Deep dive 5: user intent as permission, and the trusted path

- **`research.md`:** add a section.
  - Powerbox file pickers.
  - The EROS Trusted Window System.
  - Qubes GUI isolation.
  - User-driven access control and deployed portals, if verified.
  - What each demonstrated, and its limits: spoofing, habituation, and the
    trusted-path requirements on input and output.
- **`application.md`:** add a section and the protected-properties row.
  - Intent-derived, scoped grants for files, screen capture, keyboard and
    clipboard, as candidates.
  - The relationship to I06: grants are capabilities minted by the trusted
    UI.
  - The workstation scope: one user, many apps.
  - The second half of the agents case study: when an agent acts for the
    user, what counts as user intent?
- **Backlog:** I18 and R29 link to the section.

**Verification**

- Common checks.
- The protected-properties table now has five rows, each labelled as a
  hypothesis.

Commit: `Plan.SecurityResearch P6: user intent and the trusted path`

### P7 — Handoff, consistency pass and report

- **`handoff.md`:**
  - Add one concrete next question for a session: the proposed experiment
    from P2, framed as a question, with links.
  - Place it according to the owner's answer to Q2 (default: a new step after
    the existing step 2, since it shares its timed-run infrastructure).
  - Add the security topic to "Where things stand" in one or two sentences.
  - Do **not** fix the existing link to `reviews/2026-11-30-project-review.md`.
    It is out of scope. Mention it in the session report only.
- **Final sweep:**
  - Run all common checks across the whole repository.
  - Re-read `research.md` and `application.md` for concision. See the line
    budgets below.
  - Confirm every backlog ID referenced in `synthesis.md` exists.
  - Confirm that `decision-log.md` is unchanged since the plan started:
    `git diff --exit-code <plan-start-commit> -- decision-log.md`.
- **Session report** (not a file): the omitted leads, the known broken
  reviews link, and the remaining owner questions.

**Verification**

- Common checks, run over all Markdown files.
- `handoff.md` keeps its "Passing the work on" guidance, and its new step is
  one concrete question.

**Human review recommended:** the owner should choose which deep-dive angle
leads the experiment that follows the lying-hints proposal (Q3).

Commit: `Plan.SecurityResearch P7: handoff and consistency pass`

## Common checks

Run from `c:\Users\larsp\src\my-os-research` after each phase.

1. **Relative links and anchors resolve.** Expect exactly one known failure:
   `handoff.md` -> `reviews/2026-11-30-project-review.md`. The script was
   written during planning and has not been run. If it misreports a GitHub
   heading slug, fix the script rather than the notes.

   ```powershell
   function Slug([string]$h) { ($h.Trim().ToLower() -replace '[^\p{L}\p{N} _-]','') -replace ' ','-' }
   Get-ChildItem -Recurse -Filter *.md | Where-Object FullName -notmatch '\\\.git\\' | ForEach-Object {
     $f = $_; $text = Get-Content -Raw $f.FullName
     foreach ($m in [regex]::Matches($text, '\]\(([^)\s]+)\)|^\[[^\]]+\]:\s*(\S+)', 'Multiline')) {
       $t = if ($m.Groups[1].Success) { $m.Groups[1].Value } else { $m.Groups[2].Value }
       if ($t -match '^(https?|mailto):') { continue }
       $path, $anchor = $t -split '#', 2
       $full = if ($path) { Join-Path $f.DirectoryName $path } else { $f.FullName }
       if (-not (Test-Path $full)) { "$($f.FullName): missing file $t"; continue }
       if ($anchor -and $full -like '*.md') {
         $slugs = Get-Content $full | Where-Object { $_ -match '^#{1,6}\s' } | ForEach-Object { Slug ($_ -replace '^#+\s+','') }
         if ($anchor -notin $slugs) { "$($f.FullName): missing anchor $t" }
       }
     }
   }
   ```

2. **External links.** Open every external URL added in the phase and confirm
   it reaches the cited document. Some publishers block scripted HEAD
   requests, so check in the session's browser or fetch tool. Prefer DOI
   links.
3. **Citation audit.** Read each new paragraph in `research.md`. Every
   factual sentence must be covered by a primary-source citation in that
   paragraph, at section, table or figure level where possible, and each
   quantitative result must state its conditions.
4. **Label audit.** Every new candidate paragraph in `application.md` opens
   with a bold label. Run
   `Select-String -Path research\security\application.md -Pattern '^\*\*(Proposed adaptation|Original hypothesis)\.\*\*'`
   and compare the count with the number of candidates.
5. **Content that should not be there:**
   - `Select-String -Path research\security\*.md,synthesis.md,handoff.md -Pattern 'TODO|TBD|\?\?\?|Plan\.SecurityResearch|P[1-7]\b'`
     returns nothing. Durable documents must not cite this plan or its phases.
   - `git diff --exit-code -- decision-log.md` exits 0.
6. **Backlog coherence.** Every R or I ID mentioned in the new or changed
   text exists in `research-backlog.md`. Every backlog row added or changed in
   the phase links to an existing file and anchor (covered by check 1).
7. **Concision.**
   - `research/security/research.md` stays under about 280 lines and
     `application.md` under about 200: `(Get-Content <file>).Count`.
   - Synthesis additions stay under about 50 lines in total.
   - If a budget is exceeded, tighten the wording first and raise splitting
     the note only as an owner question (Q4).

## Documents this work updates

| Document | Change |
| --- | --- |
| `research/security/research.md` | New: map plus five deep-dive sections, with sources |
| `research/security/application.md` | New: protected-properties hypotheses, candidates per angle, agents case study, questions left to R05–R10, proposed first experiment |
| `research-backlog.md` | New rows R25–R32 and I17–I19. Links added to I04, I06, I13, R02 and R05–R10 |
| `synthesis.md` | New sections on conflicts (a) and (b). New open-question row and section on widening the threat model. A short link in "Resource validity under revocation" |
| `handoff.md` | One new next step and a one-line status addition |
| `research/exokernel/application.md` | One-line link (I13 trust question) |
| `research/gpu/research.md` | One-line link (GPU isolation) |
| `experiments/revocation/README.md` | One-line link (DMA and IOTLB invalidation). Recorded results unchanged |
| `plans/2026-11-30-security-research.md` | This plan, committed in P1 |

Not changed:

- `decision-log.md` (see below).
- `sources/OS-Research-Seed.md` (historical).
- `README.md`. Its research-notes list names only Exokernel and omits the GPU
  and SSD topics, so this session keeps that convention.
- `environment.md`. No new hardware observations.

**Decision log.** The session establishes no commitment, so it adds no entry.
If the owner later accepts any of the following, each becomes a new
decision-log entry:

- widening the threat model (superseding "Threat model: hostile applications,
  faulty drivers");
- a revisit condition for it;
- a statement of protected properties.

The argument stays in the synthesis.

## Out of scope

- Implementing or running any experiment, and creating `experiments/<name>/`.
- Answering the questions of R05–R10, or "language isolation, hardware
  isolation or both?".
- Changing the threat model.
- Fixing the missing `reviews/2026-11-30-project-review.md` link in `handoff.md`.

## Open Questions

These are for the owner. Each has a recommendation. Until the owner answers,
the executor uses the recommended default and says so in the commit body.

1. **Target of the first experiment.** The options are:
   - **(a)** I13 cost inflation in a shared-memory-pool trace replay, where
     the allocator compares regeneration-cost hints across clients;
   - **(b)** I16 placement lies in the segment-allocator replay from the
     [storage experiment](../research/ssd-storage/application.md#first-experiment);
   - **(c)** a variant of handoff step 2's timed shared-device run.

   *Recommendation: (a).* The hint is cross-budget by construction, and the
   replay is deterministic and runs on Windows like the existing cache
   replay. Flooding has a direct analogue there: touching pages to stay
   recent. It also tests the open point in the synthesis: "when estimates age
   or a competitor also needs memory". Option (c) would follow as the timed
   check of whatever the replay shows.
2. **Where the new handoff step goes.** *Recommendation:* add it as a step
   after the existing step 2 rather than first. Steps 1–2 build the shared
   replay and timing setup that the security experiment would reuse.
3. **Which deep-dive angle leads the experiment after the lying-hints
   proposal** (deliberately open in the brief). *Recommendation:* the DMA
   angle, measuring IOTLB invalidation before buffer reuse. It extends the
   existing revocation model directly, ties into I15 and handoff step 3, and
   bears on the widening question. Decide after P7, once the notes exist.
4. **Splitting the security topic.** If `research.md` cannot stay concise
   with twelve map entries and five deep dives, should it split per angle (for
   example `research/security/hints.md`)? That departs from the
   two-file convention. *Recommendation:* keep two files for this session,
   enforce the line budgets, and revisit only if a later session adds
   substantial depth.
5. **USEC and JANUS (OSDI 2026).** Should they get a backlog ID if they are
   verified? *Recommendation:* no. Keep them as map entries under mandatory
   access control. The workstation scope makes enterprise-scale MAC
   deployment secondary evidence.
6. **The proposed revisit condition for the threat model.** The synthesis
   will propose one; adopting it is the owner's call. *Recommendation:*
   revisit when Tembrafo plans native ownership of a physical device or
   support for hot-plugged external peripherals. At that point Thunderclap-style
   attacks and the trust placed in firmware become design inputs. If the owner
   agrees, record it as a new superseding decision-log entry. Do not edit the
   current one.
7. **Agents as principals.** Is the owner interested enough to give AI agents
   their own backlog ID later, once peer-reviewed sources exist?
   *Recommendation:* not now. Keep them as a case study under I06 and I18 and
   revisit when peer-reviewed work appears.
