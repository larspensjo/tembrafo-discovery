# Plan.LocalInference: should the OS understand local neural-network inference?

Status: proposed plan, 2026-11-30, revised after review. Ephemeral: durable
documents must not cite this plan or its phase numbers. They name behaviors
and link topic notes, backlog IDs and synthesis sections instead.

## Goal

The owner expects local LLMs and other neural networks to become a major
workload. Today an OS forwards an application's Vulkan, CUDA or DirectML
commands and knows nothing about inference. The owner asks whether tighter OS
integration has any use or meaning, with the example of an English spell
checker implemented with an LLM and offered by the OS to every application.
He is explicitly unsure the idea has merit, so the session must be able to
answer "no".

This plan describes a **literature research session**. It covers reading,
verifying sources, framing candidates and updating notes. It does not include
implementation or running experiments. When the session is done the
repository contains:

1. A new topic `research/local-inference/` with `research.md` (published
   findings cited to primary sources) and `application.md` (Tembrafo
   candidates and open questions that link to those findings).
2. A **workload characterisation** that tests the premise: the memory headroom
   each candidate model requires at stated context lengths and cache
   precisions, conditional bounds on decode rate and reload time, and whether
   use on a workstation is bursty-interactive or batch. Published inputs go in
   `research.md`; estimates derived from them go in `application.md`, labelled
   as hypotheses with every assumed budget named. Frame interference is left
   to the proposed experiment.
3. New backlog entries from R33 and I20 upward (minimums; see
   [ID allocation](#proposed-backlog-id-allocation)) for angles that lack an
   ID, plus links from existing IDs where the angles overlap (R04, R23, R24,
   I02, I06, I10, I13, I15). Overlapping angles get links, not duplicate IDs.
4. A synthesis section giving an **explicit, falsifiable verdict** with three
   separate conclusions, each one of: worth pursuing, not worth it, or worth it
   only under named observable conditions:
   - **B** — does inference need arbitration beyond generic admission and
     placement (R24, I02)?
   - **A1** — is a shared model service valuable compared with each
     application loading its own model?
   - **A2** — does such a service need any OS mechanism beyond facilities that
     already exist (file mapping, IPC, the platform's GPU scheduling and
     residency)?

   The section shows how the candidates fit
   [GPU ownership and task placement](../synthesis.md#gpu-ownership-and-task-placement),
   [Reclamation latency and regeneration cost](../synthesis.md#reclamation-latency-and-regeneration-cost)
   and [Application knowledge and shared budgets](../synthesis.md#application-knowledge-and-shared-budgets).
5. One proposed first experiment in `application.md`, described only, not
   built. It **extends** the existing
   [GPU placement experiment](../research/gpu/application.md#first-experiment)
   with LLM decode as the background job, keeps that experiment's image-filter
   job as a comparator, and does not create a competing GPU experiment.
6. An updated `handoff.md` with one concrete next question, and links from
   `research-backlog.md`.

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
  decision log holds outcomes only. Experiments record question, backlog IDs,
  hardware, software, date, command, results and limits in
  `experiments/<name>/` ([where to record the work](../research-workflow.md#where-to-record-the-work)).
- [Decision log](../decision-log.md): append-only. The working assumptions in
  force constrain this session:
  - interactive workstation; foreground latency under background load is
    prioritised and background progress reported; reference workloads include
    rendering frames during GPU compute;
  - server throughput as a primary goal, multi-user workloads and battery life
    are non-goals, but background throughput still matters as a check that
    foreground latency was not bought by starving other work;
  - threat model: applications potentially hostile, drivers potentially faulty,
    kernel and firmware provisionally trusted;
  - native programs and source-level APIs first;
  - experiments start on Windows and in a VM; bare-metal Linux is deferred.

  **This session adds no decision-log entry and edits none.** It proposes; it
  does not decide.
- Epistemic labels from [Seed §2](../sources/OS-Research-Seed.md#epistemic-status):
  Research finding, Proposed adaptation, Original hypothesis, Experimentally
  validated, Accepted decision. This session produces no "Experimentally
  validated" or "Accepted decision" content.
- Style precedent: [Exokernel research note](../research/exokernel/research.md).
  Section-level citations, reference-style links collected at the bottom, and
  the hardware and conditions behind each result.
- Existing GPU evidence this session builds on, not repeats:
  [research/gpu/research.md](../research/gpu/research.md) records that the
  Windows driver depends on WDDM's graphics memory manager and scheduler, that
  Vulkan queue counts establish no bound on how long graphics waits for
  compute, and the StarPU (R23) and PTask (R24) findings.
- The development PC per the [lab inventory](../environment.md): Ryzen 7
  5800X3D, two 16 GiB DDR4 modules reported at 2666, GeForce RTX 3070 Ti
  8 GiB, WD_BLACK SN850, Windows 11 Home. **No NPU.** The inventory gives
  installed capacity only; it records no renderer VRAM footprint, runtime
  workspace or free-memory budget.

### Scope rule (owner decision)

Two angles are researched together:

- **Angle A — a shared model as an OS system service.** Applications request
  capabilities (spell check, summarise, and so on); one copy of the model is
  resident and managed centrally.
- **Angle B — inference as a workload the OS manages.** Any application may run
  its own model; the OS arbitrates GPU time and memory so that the interactive
  desktop stays smooth.

Two angles are recorded **only as backlog leads** with a short map entry and
no deep reading:

- **Angle C** — the OS using learned models for its own policies (learned
  scheduling, learned caching).
- **Angle D** — an LLM agent as the user's interface to the OS (AIOS-style).
  Cross-linked to I06 and to the security investigation's agent and
  user-intent topics.

NPUs are covered as hardware context only (a map entry and the transfer
conditions), because the development PC has none.

### Relationship to the security plan

[plans/2026-11-30-security-research.md](2026-11-30-security-research.md) is
uncommitted and not yet run. It
[reserves R25–R32 and I17–I19](2026-11-30-security-research.md#proposed-backlog-id-allocation)
and already covers these topics:

- **GPU leftover memory** between clients (planned as R26);
- **hints that cross budgets**, including exhaustion by lying clients
  (planned as I17);
- **user intent as authority**, with agents as confused deputies (planned as
  I18, linking I06).

This session does **not** re-research those topics. Its threat-model content
covers only inference-specific concerns:

- shared prefix or KV caches leaking one application's text to another;
- one application steering a shared model's output that another application
  receives (prompt injection across clients);
- exhaustion of a shared model service by a hostile application.

The plan works in **either execution order**. The security session running
first is recommended, not required.

**ID allocation in both orders.** R33 and I20 are **minimums**. The reserved
ranges R25–R32 and I17–I19 are never used by this session, even if the
security session committed fewer IDs than it reserved.

- Before each phase that adds rows, list the existing IDs:
  `Select-String -Path research-backlog.md -Pattern '^\| (R\d+|I\d+) \|' | ForEach-Object { $_.Matches[0].Groups[1].Value }`.
- Start at the larger of R33 (I20) and one above the highest committed R (I)
  ID. Check that every ID to be added is absent from that list before
  committing. A collision stops the phase until resolved.

**Security cross-links, resolved per topic.** For each of the three topics
above, search the backlog for a row whose *subject* matches the topic (read
the "System"/"Idea" and question cells; do not assume the planned number):

- If a matching row exists, link it by its actual ID.
- If none exists — because the security session has not run, or dropped or
  renumbered that lead — name the concern in plain words in the note and add
  it to a short "Left to the security investigation" list in
  `application.md`. Record the missing link in the session report so the
  later session adds it.

## Rules for sources and verification (all phases)

- **Treat the brief's facts as leads.** They were recalled from memory. Each
  must be checked against a primary source before it enters a note: the paper
  (DOI, publisher or authors' PDF), a specification, or official project or
  vendor documentation. News and blogs may only help locate the primary
  source. A vendor page is primary only for the vendor's own claims, and the
  note labels it as a vendor claim.
- **If a claim cannot be verified, leave it out.** Do not soften it into a
  hedged version. List omitted leads in the phase's commit body.
- **Label preprints and workshop papers** as not peer reviewed or preliminary.
- **Cite at section level** where the source allows (§, table, figure). For
  every quantitative result, record the hardware, model, workload and baseline
  the source reports.
- **Date platform facts.** Vendor AI platforms change names and requirements
  often. Record the documentation date or version for every platform claim
  (for example "Microsoft Learn, retrieved 2026-12-xx").
- **Record transfer conditions** for every vendor-platform or serving-system
  finding:
  - In `research.md`, state the **stated goal** as a finding: the goal the
    authors or vendor give for building it (battery, storage, server
    throughput, privacy, developer convenience). Where a source documents why
    a *different* operator adopted it, record that separately. Where no
    source states a reason, write **"adoption reason undocumented"** rather
    than inferring one.
  - In `application.md`, judge in a "Transfer conditions" table whether the
    stated goal holds for a **single-user workstation with a discrete 8 GiB
    GPU, no NPU and no unified memory**. An undocumented adoption reason does
    not block the judgement; assess the authors' stated goal. Battery life and
    server throughput are non-goals here. Mobile storage pressure, unified
    memory and NPUs are absent. Cross-request prefix sharing in serving
    systems conflicts with the hostile-application threat model and must be
    marked as such.
- **Record adoption outcomes** where sources document them: which platform
  APIs shipped to stable, were renamed, restricted or withdrawn, and which
  serving techniques were adopted by other systems.
- **Label `application.md` content.** Every candidate paragraph opens with a
  bold label (`**Proposed adaptation.**` or `**Original hypothesis.**`).
  Estimates derived from published specifications (model bytes, token rates
  from bandwidth, reload times) are `**Original hypothesis.**` until measured.
- **Name assumed budgets.** Any estimate that depends on a quantity the
  sources and the inventory do not give (renderer VRAM footprint, runtime
  workspace, free RAM) states the assumed value or range explicitly and
  labels it as an assumption.
- **Mark effort claims as hypotheses.** Any statement that AI assistance
  lowers implementation or verification effort is a hypothesis.

### Leads from the brief that must be verified

| Lead | Check | Phase |
| --- | --- | --- |
| Apple Foundation Models framework and Apple Intelligence on-device model | Apple developer documentation and Apple's foundation-model technical report: interface shape (sessions, guided generation, tool calling), model size, which devices, how the model is updated and how app-side adapters track base-model versions, resource limits exposed to apps. Vendor claims | P5 |
| Microsoft Windows AI APIs, Phi Silica, Windows ML, "Copilot Runtime" | Microsoft Learn: current product names, NPU / Copilot+ PC requirement, access restrictions (limited-access feature), how Windows ML distributes execution providers, versioning. Confirm whether "Copilot Runtime" is still the current name | P5 |
| Android AICore and Gemini Nano | Android developer and ML Kit GenAI documentation: system service, model updates, per-app quotas or foreground restrictions, supported devices. Check whether a proofreading API exists | P5, P6 |
| Chrome built-in AI (Prompt API, Summarizer, Writer/Rewriter, Proofreader) | Chrome developer documentation and the W3C Web Machine Learning CG explainers: hardware requirements (VRAM, disk), shared model across origins, download policy, which APIs reached stable and when | P5, P6 |
| WDDM scheduling and memory management | Microsoft Learn: hardware-accelerated GPU scheduling (WDDM version), compute preemption granularity, process scheduling priority classes, VidMm residency and per-process video-memory budgets (`QueryVideoMemoryInfo`), D3D12 `Evict`/`MakeResident` and `OfferResources`/`ReclaimResources` | P3 |
| User-level GPU controls on Windows | Which controls an ordinary (non-administrator) process or the user can apply: CPU process priority class; GPU scheduling priority class and whether it needs privilege; D3D12 command-queue priority levels and which need privilege; Vulkan queue global priority (`VK_KHR_global_priority` or the EXT form) and whether the NVIDIA driver exposes it; the system-wide hardware-accelerated GPU scheduling switch; per-application GPU preference in Windows graphics settings | P3, used in P7 |
| Windows observability of per-process GPU memory and time | Documentation for the "GPU Engine" and "GPU Process Memory" performance counters or an equivalent documented source, so the experiment can observe residency and GPU time per process | P3, used in P7 |
| Linux DRM arbitration | Kernel documentation for the DRM GPU scheduler, per-client usage accounting (fdinfo) and any merged device-memory cgroup controller, with kernel version | P3 |
| NVIDIA compute preemption, MPS, MIG on a GeForce card | NVIDIA architecture whitepaper or documentation for compute-preemption granularity on Ampere; whether MPS and MIG apply to an RTX 3070 Ti on Windows. Do not claim anything about the local card beyond the documentation | P3 |
| GPU sharing for DNN inference | REEF (OSDI 2022), PipeSwitch (OSDI 2020), Clockwork (OSDI 2020), Orion (EuroSys 2024), Paella (SOSP 2023). Venues, mechanisms, measured latency results with hardware | P3 |
| Classic GPU scheduling for interactive work | TimeGraph (USENIX ATC 2011) or Gdev (USENIX ATC 2012). Reuse the existing PTask reference rather than re-citing it | P3 |
| Consumer-hardware CPU/GPU inference placement | PowerInfer (SOSP 2024); llama.cpp documentation for partial GPU offload, batch and micro-batch size options, and its Vulkan backend | P3 |
| Decode is memory-bandwidth bound | Pope et al., "Efficiently Scaling Transformer Inference" (MLSys 2023) or an equivalent peer-reviewed roofline analysis | P2 |
| Model sizes and quantisation | Model cards for small open models (e.g. Llama 3.2 1B/3B, Phi-4-mini, Gemma 3, Qwen 2.5): parameters, layers, KV heads, head dimension, context length, licence. GPTQ (ICLR 2023) or AWQ (MLSys 2024) for 4-bit accuracy; llama.cpp quantisation documentation for bytes per weight and supported KV-cache precisions | P2 |
| Hardware bandwidth figures | NVIDIA RTX 3070 Ti specification (memory bandwidth), PCIe 4.0 x16 bandwidth, DDR4-2666 dual-channel theoretical bandwidth, WD_BLACK SN850 sequential-read rating (reuse the existing data-sheet link) | P2 |
| Paged KV cache | Kwon et al., vLLM / PagedAttention (SOSP 2023): paging mechanism, sharing, and the swap-versus-recompute comparison with its conditions | P4 |
| Prefix sharing | Zheng et al., SGLang / RadixAttention (NeurIPS 2024) | P4 |
| Weights from storage | llama.cpp memory-mapped GGUF loading (documentation); Alizadeh et al., "LLM in a flash" (ACL 2024); FlexGen (ICML 2023) only if needed | P4 |
| Cross-process GPU memory sharing | D3D12 shared heaps or Vulkan external memory documentation: whether two processes can map one VRAM allocation | P4 |
| KV-cache sharing as a leak | Wu et al., "I Know What You Asked: Prompt Leakage via KV-Cache Sharing in Multi-Tenant LLM Serving" (NDSS 2025, confirm); timing side channels in LLM serving (preprints, label them) | P5 |
| Prompt injection across content | Greshake et al., "Not what you've signed up for" (AISec 2023, confirm venue) | P5 |
| OS spell-check services | Apple `NSSpellChecker` documentation; Microsoft Spell Checking API (`ISpellChecker`) documentation; Hunspell project documentation | P6 |
| LLM grammatical error correction | A peer-reviewed or clearly labelled preprint evaluation of LLMs on GEC benchmarks (over-correction, latency); Chrome Proofreader and ML Kit proofreading documentation from P5 | P6 |
| Inference non-determinism | A primary source showing that outputs vary across batch sizes, kernels or hardware even with greedy decoding. If only blogs exist, omit | P6 |
| Learned OS policies (angle C) | LinnOS (Hao et al., OSDI 2020) | P1, map only |
| LLM agent OS (angle D) | AIOS (Mei et al.): arXiv ID and any peer-reviewed venue | P1, map only |
| NPUs | Microsoft Copilot+ PC NPU requirement (TOPS figure); Apple Neural Engine or Android NPU documentation only as context | P1, map only |

Cap each deep dive at roughly 6–10 primary sources. More would make the notes
hard to keep concise.

## Proposed backlog ID allocation

Assign in order of first appearance, starting at the minimums and following
the [collision rule](#relationship-to-the-security-plan). If verification
drops an entry, renumber the later ones before that phase's commit so this
session's sequence has no gaps. Once committed, an ID is permanent. The
numbers below assume no committed ID above R32 or I19.

| ID | Kind | Name | Question to investigate | Angle |
| --- | --- | --- | --- | --- |
| R33 | Lead | On-device model services (Apple Foundation Models, Windows AI APIs, Android AICore, Chrome built-in AI) | What do shipped OS- or browser-level model services promise applications about interface, sharing, versioning, permissions and resource control, and what happened after shipping? | A |
| R34 | Lead | GPU sharing and preemption for DNN inference (REEF, PipeSwitch, Clockwork, Orion) | Which mechanisms let latency-critical work share a GPU with neural-network inference, at what preemption granularity, and which need control below the driver? | B, links R24 |
| R35 | Lead | Paged KV-cache management (vLLM PagedAttention, SGLang) | How do serving systems page, share, swap or recompute KV cache, and which of those mechanisms survive a single-user setting with hostile applications? | Memory, links I13 |
| R36 | Lead | Learned OS policies (LinnOS) | When does a learned model inside an OS policy beat a heuristic after counting inference cost, misprediction and retraining? | C, links I11. Not researched this session |
| R37 | Lead | LLM agents as the OS interface (AIOS) | What does an agent-facing OS interface need beyond existing APIs, and whose authority does the agent exercise? | D, links I06 and the security agent/user-intent row. Not researched this session |
| I20 | Idea | Shared inference service | Is one shared model service worth more than per-application copies, and which parts of it need OS mechanisms beyond existing file mapping, IPC and GPU scheduling, rather than a user-space service or a linked library? | A |

**Conditional ID for angle B.** No idea ID is allocated for angle B up front.
P7 allocates the next free I ID ("Inference-aware GPU and memory arbitration")
**only if** the literature identifies an inference-specific property whose
arbitration R24 and I02 do not cover, as defined in the B verdict conditions
(P2, finalised in P7). A frame-time threshold crossing alone never justifies
it: that is evidence for generic admission or placement. Otherwise angle B is
recorded as links from R24 and I02, and no ID is created. Since the
experiment is not run in this session, the usual outcome is that the ID stays
unallocated and the experiment's results decide later.

No new ID is planned for:

- **CPU/GPU placement of inference** (PowerInfer, llama.cpp offload): R23's
  question applied to inference. R23 gets a link.
- **Model memory as reclaimable memory:** I13 applied to weights and KV cache.
  I13 gets a link; R35 covers the serving-system literature.
- **Latency objectives on inference requests:** I10. I10 gets a link.
- **Running inference on a native driver** (Vulkan compute versus CUDA): I15.
  I15 gets a link.
- **Library versus service placement of the model:** the existing synthesis
  row "Where should policy execute?" (R01, R15, R18) and R04 MirageOS. R04
  gets a link.
- **GPU leftover memory, lying hints, user intent and agents as deputies:**
  the security investigation's rows, resolved per topic.
- **NPUs:** map entry only.

## Phases

Run every command from `c:\Users\larsp\src\my-os-research` in PowerShell.
Each phase ends with one commit. The headline is
`Plan.LocalInference P<n>: <summary>` and the trailer is
`Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. The commit body
lists leads omitted because they could not be verified.

The [common checks](#common-checks) run in every phase, from the phase given
for each. Phase-specific checks are additional.

### P1 — Map of angles and backlog entries

The smallest complete slice: the topic exists, every angle has a verified map
entry, and the backlog links to it.

- **Before any edit:**
  - Record the plan-start commit (`git rev-parse HEAD`) for the final
    decision-log check.
  - Run the link checker (common check 1) and save its output as the
    **link baseline**. Verify each baseline finding by hand: it must be a real
    broken link or a known checker defect, not a missed edit. The review run
    reported two findings: the `handoff.md` link to
    `reviews/2026-11-30-project-review.md` and the security plan's link to the
    Seed R05 anchor. The R05 heading exists, so that finding is likely a
    checker defect (see check 1). Paste the verified baseline into the P1
    commit body.
  - Apply the [ID allocation rules](#relationship-to-the-security-plan): list
    existing IDs, fix this session's starting IDs, and resolve which security
    topics have rows.
- Create `research/local-inference/research.md` with:
  - **Scope.** Two or three sentences: the question (does the OS gain anything
    by understanding local inference?), the two researched angles, the two
    lead-only angles, and the workstation scope by link to the decision log,
    without paraphrasing the log as a decision.
  - **Map of angles.** One short entry per angle, at most about four lines:
    problem, mechanism, the main demonstrated result with its conditions, the
    main limitation, adoption where documented, and the backlog ID. Entries:
    platform model services (A); GPU sharing for DNN inference (B);
    CPU/GPU placement on consumer hardware (B, R23); KV-cache and weight
    memory (R35, I13); inference-specific threats (security rows linked or
    named per topic); learned OS policies (C); LLM agents as the OS interface
    (D); NPUs (hardware context only).
  - Mark each entry as **researched** (deep dive follows) or **lead only**.
  - A sources list in reference-link style.
- **`research-backlog.md`:**
  - Add rows R33–R37 and I20 from the table above. The "Starting point"
    column links to the relevant map entry for now. R37's starting point also
    links I06 and, if it exists, the security row on user intent and agents.
  - Add links (keeping existing links) from R04, R23, R24, I02, I10, I13 and
    I15 to the relevant map entry.
- Commit this plan file in the same commit. Do not commit the security plan
  with it.

**Verification**

- Common checks 1–3, 5–7. (Check 4, the label audit, starts in P2 when
  `application.md` exists.)
- Every leads-table row used in P1 is cited in `research.md` or listed as
  omitted in the commit body.
- `Select-String -Path research-backlog.md -Pattern '^\| (R3[3-7]|I20) \|'`
  returns exactly one row per allocated ID (adjust the pattern if the range
  shifted), and no ID appears twice in the backlog.
- Every new ID appears in the topic note:
  `Select-String -Path research\local-inference\research.md -Pattern 'R33|R34|R35|R36|R37|I20'`.
- Angles C and D have map entries and backlog rows but no deep-dive section.

Commit: `Plan.LocalInference P1: map local-inference angles and add backlog entries`

### P2 — Testing the premise: the workload on this workstation

This phase comes first among the deep dives because every later judgement
depends on it, and it is the part most able to falsify the owner's premise.
Its conclusions are **conditional estimates**: the inputs support headroom
requirements and bounds, not statements about fit next to a renderer or about
how long the renderer waits.

- **`research.md`:** add a section "The workload on a workstation" with
  published inputs only:
  - parameters, layer counts, KV heads, head dimension, context length and
    licence for three to five openly licensed models of roughly 1–8B
    parameters with published configurations;
  - bytes per weight for common 4-bit and 8-bit formats, the KV-cache
    precisions the runtime supports, and the published accuracy cost of
    4-bit quantisation with its conditions;
  - the finding that autoregressive decode at small batch is limited by memory
    bandwidth (every generated token reads the weights), and that prefill is
    compute-bound;
  - peak memory bandwidth of the RTX 3070 Ti, theoretical DDR4-2666
    dual-channel bandwidth, PCIe 4.0 x16 bandwidth and the SN850
    sequential-read rating, each from its specification;
  - any primary source on how people use local or on-device models
    (interactive bursts, long sessions, background batch). If none exists,
    say so; do not substitute assumptions.
- **`application.md`:** create it.
  - **Intro.** Link the findings.
  - **Headroom table** (`**Original hypothesis.**`, derived from the cited
    inputs, not measured). For each model and quantisation, at stated context
    lengths (for example 2k, 8k and the model maximum) and stated KV-cache
    precisions (16-bit and 8-bit):
    - weight bytes, KV-cache bytes, and an **assumed** runtime-workspace
      allowance, named as an assumption;
    - the total headroom the model requires on the GPU and, separately, in
      RAM.

    Do **not** conclude whether a model fits "alongside a renderer": the
    renderer's VRAM footprint is unknown. Instead show, for a labelled range
    of assumed renderer footprints, which rows would leave headroom in 8 GiB,
    and state that the experiment must measure the actual footprint.
  - **Bounds** (`**Original hypothesis.**`):
    - an upper bound on decode tokens/s from peak bandwidth, on the GPU and on
      the CPU;
    - a lower bound on weight-reload time from the SSD rating and PCIe peak
      bandwidth, stated as optimistic (real transfers are slower).

    Show each derivation (formula or one-line arithmetic). State that time per
    generated token is **not** the time the renderer waits for the GPU; that
    depends on submission granularity, preemption and the scheduler, and is
    left to the experiment.
  - **Usage patterns.** Bursty-interactive (a spell check per keystroke pause,
    a summary on request) versus batch (indexing a mailbox). Name which
    pattern each angle depends on.
  - **Verdict conditions (draft).** Observable conditions under which each of
    B, A1 and A2 would be worth pursuing, and what result would make each
    "not worth it". Working values are **provisional**; the owner sets the
    final values before the experiment runs (see
    [Calls made by Claude](#calls-made-by-claude-open-to-owner-challenge)).
    - **B (inference-specific arbitration).** All three must hold:
      1. *Harm:* background decode raises the renderer's p95 frame time more
         than 10 % above its solo baseline **and** above 16.7 ms (provisional).
      2. *Controls fail:* none of the user-level controls listed in P7
         restores the renderer below that threshold while decode keeps the
         background-progress criterion (provisional: at least 50 % of its solo
         tokens/s for a long generation, and time-to-first-token for a short
         interactive request no more than double its solo value).
      3. *Inference-specific:* the image-filter comparator, at matched
         per-submission GPU time and matched GPU busy fraction, either stays
         within the threshold or is restored by a control that fails for
         decode; **and** the difference is attributable to a named
         inference property (weight residency or reload, KV-cache growth over
         a long generation, memory-bandwidth saturation, prefill bursts) by an
         observation the experiment records (VRAM residency, reload events,
         per-process GPU time).

      If 1 and 2 hold but 3 does not, the need is generic admission or
      placement, and angle B folds into R24 and I02. If 1 fails, no OS
      arbitration beyond today's is indicated for this workload.
    - **A1 (value of a shared service).** At least two concurrently used
      applications would load the **same artifact** — the same weights file,
      version and quantisation, not merely the same family — and either the
      duplicated copies exceed the headroom left by an assumed foreground
      budget, or reload after eviction exceeds an interactive latency target
      the note states. If realistic applications pin different models or
      versions, A1 is "not worth it" for weight sharing, whatever the memory
      arithmetic says.
    - **A2 (OS mechanism beyond existing facilities).** The baseline is a
      user-space service that owns one resident copy and serves clients over
      existing IPC, with file-mapped weights and the platform's existing GPU
      scheduling and residency. A2 is worth pursuing only if P5 names a
      specific property that baseline cannot provide — for example
      attributing GPU time and memory to the requesting client for budgets,
      prioritising one client's request relative to the foreground renderer,
      reclaiming the service's VRAM without a callback, or granting access to
      an application's text without the application copying it to the
      service — and the property matters to a verdict condition above.

**Verification**

- Common checks 1–7.
- Every number in the headroom and bounds tables traces to a cited input in
  `research.md` or to a named assumption, and shows its derivation.
- `Select-String -Path research\local-inference\application.md -Pattern 'measured|fits alongside|fit alongside'`:
  read each hit; no sentence claims a local measurement or an unconditional
  fit next to a renderer.
- Each verdict condition names a metric, a comparison and a threshold, and the
  provisional values are labelled provisional.

**Human review recommended:** the owner should check the characterisation
against his own expectations of local-model use, may substitute models he
actually uses, and may challenge the provisional thresholds before the deep
dives rely on them.

Commit: `Plan.LocalInference P2: characterise the local inference workload and draft verdict conditions`

### P3 — Angle B: what the platform already arbitrates, and what is inference-specific

Angle B must justify itself as distinct from R24 and I02. This phase
establishes the baseline first.

- **`research.md`:** add a section "GPU arbitration today and for inference".
  - **What WDDM already does**, with WDDM versions: GPU scheduling (including
    hardware-accelerated GPU scheduling), compute preemption granularity,
    process scheduling priority classes, video-memory residency, per-process
    budgets and the eviction / offer-and-reclaim interfaces.
  - **User-level controls and observability on Windows**: which of the
    controls in the leads table an ordinary process or the user can apply,
    which need privilege, and which counters expose per-process GPU memory and
    time. P7's experiment uses only controls listed here.
  - **What Linux DRM already does**: the DRM GPU scheduler, per-client usage
    accounting, any merged device-memory cgroup, with kernel version. Note
    that observing it locally is deferred by the decision log.
  - **What the hardware exposes**: Ampere compute preemption as NVIDIA
    documents it; whether MPS or MIG apply to this card on Windows.
  - **DNN-specific GPU sharing research** (R34): REEF, PipeSwitch, Clockwork,
    Orion or Paella as verified. For each: the problem, the mechanism, the
    latency result with hardware and workload, and the stated goal
    (datacentre multi-tenancy, SLO serving) or "adoption reason
    undocumented". Classic interactive GPU scheduling (TimeGraph or Gdev) as
    the non-DNN baseline.
  - **Placement on consumer hardware** (R23 applied): PowerInfer and
    llama.cpp partial offload as verified, with hardware and results.
  - **Inference on a native driver** (I15): whether common runtimes can run on
    Vulkan compute alone, as their documentation states.
- **`application.md`:**
  - **What is inference-specific?** A table with one row per candidate
    property — long token-by-token decode loops, very large resident weights,
    KV-cache growth, bursty interactive use, prefill bursts — and columns:
    what WDDM/DRM already arbitrate for it, what R24/I02 already plan to cover,
    what generic compute (the image filter) would also exhibit, and what, if
    anything, remains. Label rows `**Original hypothesis.**`. Each remaining
    item names the observation that would show it in the experiment.
  - **Processor placement and residency.** With 8 GiB VRAM a resident model
    plus KV cache competes with the renderer. Compare, as hypotheses:
    resident on GPU; evicted and reloaded on demand; small model on the CPU
    (5800X3D, 32 GiB RAM); split layers. Link R23 and the
    [CPU/GPU task model](../research/gpu/application.md#a-cpugpu-task-model).
    Note that CPU decode competes with the renderer's CPU threads and memory
    bandwidth.
  - **Candidates** (each labelled), for example: treat a decode loop as a
    sequence of short GPU tasks the existing task model can preempt between;
    expose inference intent through I10's latency objectives rather than a new
    interface. State explicitly that the preferred outcome is **reusing**
    R24/I02 mechanisms unless the table shows a gap.
  - **Transfer conditions** table (start it here; P4 and P5 add rows): one
    row per serving-system finding, with columns "stated goal", "adopted
    elsewhere, and why (or undocumented)" and "holds for the workstation?".
- **Backlog:** R23, R24, R34 and I02 link to the new application section.

**Verification**

- Common checks 1–7.
- The "what is inference-specific?" table has a filled "what remains" cell for
  every row, and at least one row may legitimately read "nothing".
- Every WDDM and DRM claim carries a documentation version or date.
- Every user-level control is marked as available to an ordinary process,
  requiring privilege, or unverified.
- Every serving-system finding has a transfer row.

Commit: `Plan.LocalInference P3: GPU arbitration for inference and processor placement`

### P4 — Model memory as reclaimable, regenerable OS memory

- **`research.md`:** add a section "Weights and KV cache as memory".
  - Weights: memory-mapped model files (llama.cpp GGUF), sharing of a
    read-only mapping across processes, and loading from flash ("LLM in a
    flash") with its device and conditions. Cross-process sharing of GPU
    memory (D3D12 shared heaps or Vulkan external memory) as documented.
  - KV cache: PagedAttention's paging and copy-on-write sharing; the published
    comparison of swapping versus recomputing evicted KV blocks, with its
    hardware and conditions; RadixAttention's prefix reuse.
  - Reuse the existing Fuchsia discardable-memory and BRUMM references in
    [research/exokernel/research.md](../research/exokernel/research.md#related-research-on-caching-and-reclamation)
    by link rather than re-citing them.
- **`application.md`:** add a section and transfer rows.
  - Map the two kinds of model memory onto I13: weights are file-backed,
    reloadable and shareable (regeneration cost = I/O plus upload); KV cache is
    recomputable (regeneration cost = prefill time, which grows with context).
  - Candidates (labelled): weights as a shared, discardable, file-backed object
    the OS can evict from VRAM and reload; KV cache as a declared-reclaimable
    region with a cost hint; per-client KV pages that are never shared across
    applications.
  - For each candidate, say whether existing facilities (file mapping, D3D12
    offer/reclaim or eviction, shared GPU allocations) already provide it to a
    user-space service. This feeds A2.
  - Note where the hostile-app threat model forbids a serving technique
    (cross-client prefix sharing) and what that costs in memory.
  - Note which of these the existing reclamation questions already cover
    (guards, pinning, teardown latency) and which are new (VRAM rather than
    RAM; regeneration that needs the contended GPU).
  - **Rust and modern hardware.** What changes, if anything: typed handles for
    "weights resident / evicted", PCIe 4.0 and NVMe reload rates.
- **`synthesis.md`:** no new section yet. P7 adds the cross-reference.
- **Cross-links:** add a one-line link from the open-questions paragraph of
  [research/exokernel/application.md](../research/exokernel/application.md#reclaimable-memory-and-regeneration-cost)
  to the new section. Backlog: I13 and R35 link to it.

**Verification**

- Common checks 1–7.
- The swap-versus-recompute result carries its hardware, model and sequence
  lengths from the source.
- Each candidate states which regeneration cost it relies on, how that cost is
  observed, and whether an existing facility already provides it.

Commit: `Plan.LocalInference P4: model weights and KV cache as reclaimable memory`

### P5 — Angle A: platform model services, the OS boundary and inference-specific threats

- **`research.md`:** add a section "Shipped model services".
  - A comparison table for Apple, Microsoft, Android and Chrome with columns:
    interface shape (capability-level API, generic prompt API, raw
    tensor/graph submission), model sharing across apps, update and
    versioning policy (including whether apps can pin a model version),
    permissions, resource control exposed to apps, hardware requirement,
    the vendor's stated goal (or "adoption reason undocumented"), and the
    documented outcome after shipping (stable, restricted, renamed,
    withdrawn). Every cell is a dated vendor claim or marked unknown.
  - **Inference-specific threats** (findings only): KV-cache or prefix
    sharing as a cross-tenant leak, prompt injection through processed
    content, as verified. For GPU leftover memory, lying clients and agents,
    link the security rows resolved per topic, or name the concern.
- **`application.md`:**
  - **Transfer conditions** rows for each platform: does its stated goal
    (battery, one copy on storage-constrained phones, NPU availability,
    privacy versus cloud, developer convenience) hold on this workstation?
  - **Value of sharing (A1).** Whether the platforms' versioning policies
    mean applications share one artifact or pin their own, and what that
    implies for the A1 condition.
  - **What needs the OS and what does not (A2).** Compare against the
    baseline of a user-space service that owns one resident copy and serves
    clients over existing IPC. A table separates, for each property a shared
    service needs — weights file-mapped and shared across processes, GPU
    priority relative to the renderer, attributing GPU time and memory to the
    requesting client, reclaim under pressure, capability-mediated access to
    an application's text — whether existing facilities already provide it to
    that service, what a linked library could provide instead, and what, if
    anything, needs a new OS mechanism. Label rows as hypotheses.
  - **Where the service runs** (kernel, user-space system service, linked
    library) stays **open**. Link the synthesis row
    [Where should policy execute?](../synthesis.md#open-architectural-questions)
    (R01, R15, R18) and R04 MirageOS, and weigh it against the synthesis
    principle "Keep a default library policy in the comparison"
    ([section](../synthesis.md#application-specific-policy-and-system-wide-resource-control)).
    Note that the seed's
    [architectural sketch](../sources/OS-Research-Seed.md#hypothetical-architectural-combination-from-the-initial-discussion)
    puts an "AI engine" over a specialised library OS, and that the sketch is
    not a commitment.
  - **Interface shape** stays **open**: list capability-level, generic prompt
    and raw tensor/graph submission with what each implies for sharing,
    versioning, accounting and the threat model. Do not choose.
  - **Inference-specific threat model.** For a shared service: it sees text
    from every app; cross-app leakage through shared KV/prefix state; one app
    steering output delivered to another; exhaustion by a hostile client.
    Candidates (labelled): per-client KV isolation, per-client budgets on the
    service, outputs treated as untrusted data by the receiving app.
- **Backlog:** R33 and I20 link to the section; I06 links to the threat-model
  subsection.

**Verification**

- Common checks 1–7.
- Every platform-table cell is dated, cited or "unknown".
- Every platform has a transfer row.
- The A2 table has, for every property, a filled "existing facility" cell
  compared against the user-space-service baseline.
- The two deliberately open questions (interface shape, where the service
  runs) are presented as open, with alternatives, and not answered. Read the
  section to confirm.
- No security-plan topic is re-researched: the threat subsection cites only
  inference-specific sources and links or names the rest.

**Human review recommended:** the owner should read the A1 and A2 sections;
they carry most of the weight of the angle-A verdict.

Commit: `Plan.LocalInference P5: shipped model services, the OS boundary and inference threats`

### P6 — Worked example: an LLM spell checker as an OS service

- **`research.md`:** add a short section "Spell checking today and with an
  LLM".
  - What `NSSpellChecker` and the Windows Spell Checking API offer: the
    interface, languages, custom dictionaries, per-app versus system state,
    and whether checking is synchronous.
  - Hunspell as the dictionary engine baseline (documentation).
  - Published evaluations of LLMs on grammatical error correction:
    over-correction, quality, latency, with conditions and preprint labels.
  - The shipped proofreading APIs from P5 (Chrome Proofreader, ML Kit
    proofreading) as verified.
  - Output variability with fixed inputs, if a primary source exists.
- **`application.md`:** add a section "Worked example: spell checking".
  - A comparison table, dictionary checker versus LLM checker, on cost per
    check, latency per keystroke pause, resident memory, determinism and
    predictability, and failure modes (silent rewrites, hallucinated
    corrections). Use P2's bounds for the LLM column, labelled as hypotheses
    with their assumptions.
  - **What an app-facing contract must promise**, as candidates: spans and
    offsets rather than rewritten text, a latency bound with a dictionary
    fallback, a model version the app can observe, no retention of the app's
    text, behaviour under eviction (degraded answer versus wait).
  - Whether the example needs angle B, A1, A2, several or none, as a
    one-paragraph hypothesis that P7 uses.

**Verification**

- Common checks 1–7.
- Every row in the comparison table has a citation or a hypothesis label.
- The contract list says, for each item, whether a user-space service or
  library could keep it with existing facilities or whether it needs an OS
  mechanism.

Commit: `Plan.LocalInference P6: spell checking as a worked example`

### P7 — Verdict, synthesis and the proposed experiment

- **`application.md`:**
  - **Verdict conditions (final).** Refine P2's draft for B, A1 and A2 with
    what P3–P6 found. Each condition names an observable metric, comparison
    and threshold; provisional values stay labelled provisional.
  - **First experiment (proposed, not built).** An extension of the
    [GPU placement experiment](../research/gpu/application.md#first-experiment)
    that reuses its renderer, frame-time measurement and recording rules. It
    runs decode **and** the existing image-filter job as background
    workloads, so that inference can be distinguished from generic compute.
    State:
    - **Question:** does background decode under WDDM's current scheduling
      raise the renderer's p95 frame time beyond the provisional threshold;
      do user-level controls restore it while decode keeps the
      background-progress criterion; and does any remaining harm differ from
      the image filter's in a way a named inference property explains?
    - **Backlog IDs:** R23, R24, I02, I13, R34, I20.
    - **Workloads:** a small quantised model from P2's table run by a
      documented runtime with a Vulkan backend on the RTX 3070 Ti, with a
      fixed prompt set covering short interactive requests and one long
      generation; and the GPU experiment's image filter as the comparator.
    - **Matching:** choose filter tile sizes whose per-submission GPU time and
      overall GPU busy fraction match decode's, measured in solo runs, so the
      two background jobs differ mainly in their inference properties.
    - **Conditions:** renderer alone; each background job alone; renderer plus
      each background job; decode on the GPU, on the CPU and split across
      both; model resident versus evicted and reloaded between bursts.
    - **Submission granularity:** vary decode's prefill batch and micro-batch
      size and the number of tokens generated per submission where the
      runtime allows; vary the filter's tile size over the same range of
      per-submission GPU time.
    - **User-level controls** (only those P3 verified as available): CPU
      process priority class; GPU scheduling or queue priority where an
      ordinary process can set it; the hardware-accelerated GPU scheduling
      switch (system-wide, set by the user); smaller submissions as above;
      pacing (a fixed delay between submissions); CPU or split placement.
      Apply each to both background jobs.
    - **Background-progress criterion (provisional):** a control succeeds
      only if the renderer meets the threshold **and** decode keeps at least
      50 % of its solo tokens/s on the long generation and no more than double
      its solo time-to-first-token on short requests; the filter keeps at
      least 50 % of its solo throughput.
    - **Metrics:** renderer p95 and p99 frame time; tokens/s and
      time-to-first-token; filter throughput; per-process VRAM use and
      residency changes, reload time, and per-process GPU time from the
      counters P3 verified; CPU utilisation.
    - **Distinguishing observation:** an inference-specific need is indicated
      only if a control restores the renderer for the matched filter but not
      for decode, and the recorded residency, reload or bandwidth
      observations attribute the difference to a named inference property.
      Harm that both jobs show and the same controls fix (or fail to fix)
      equally indicates generic admission or placement, which folds into
      R24/I02.
    - **Recording instruction for the future runner:** the experiment's
      `experiments/<name>/README.md`, created by whoever runs it, records the
      question, backlog IDs, hardware, software (driver, runtime version and
      commit, model file and digest, quantisation), date, exact command,
      warm-up, repetitions, results and limits, as the
      [research workflow](../research-workflow.md#where-to-record-the-work)
      requires. The result is linked back from this topic note and from the
      GPU application note. This session creates no README and records no
      result.
    - **Limits:** Windows only (decision log), one GPU, stock driver; no
      claim about Linux DRM.
    - **Results that change a candidate:** which outcome supports angle B's
      conditional ID, which folds B into R24/I02, which favours CPU placement,
      and which bears on A1 (reload cost after eviction).
    - **Dependency:** the GPU experiment's renderer harness is not built yet;
      this extension runs in the same session after it.
- **`synthesis.md`:** add a section "Local inference as an OS workload"
  (about 30–40 lines).
  - Three separate conclusions — **B**, **A1** (value of a shared service)
    and **A2** (OS mechanism beyond existing facilities) — each one of: worth
    pursuing; not worth it; worth it only under the named conditions. A1 and
    A2 must not be merged: a positive A1 with a negative A2 means a user-space
    service on existing facilities suffices. B must be able to read "nothing
    inference-specific; folds into R24 and I02". Mark all recommendations
    **Proposed**.
  - How the candidates fit
    [GPU ownership and task placement](../synthesis.md#gpu-ownership-and-task-placement),
    [Reclamation latency and regeneration cost](../synthesis.md#reclamation-latency-and-regeneration-cost)
    and [Application knowledge and shared budgets](../synthesis.md#application-knowledge-and-shared-budgets).
    Add one sentence with a link from each of those sections only if it
    helps a reader find the new one; do not restructure them.
  - The two open questions (interface shape; where the service runs), linked
    to the existing row "Where should policy execute?". No new
    open-architectural-questions row.
  - **If any conclusion is positive**, name — but do not write — a follow-up
    owner decision: adding local inference to the decision log's reference
    workloads, as a new working-assumption entry superseding "Target an
    interactive workstation". Word it as a proposal.
- **Conditional ID.** Allocate the next free I ID for angle B only under the
  rule in [ID allocation](#proposed-backlog-id-allocation). Otherwise add the
  "folds into" outcome, or "pending the decode experiment", as links from R24
  and I02.
- **Cross-links:** add a one-line pointer after the
  [GPU first experiment](../research/gpu/application.md#first-experiment) to
  the decode extension. Keep it to a link; do not change the GPU experiment.

**Verification**

- Common checks 1–7.
- The verdict section contains, for each of B, A1 and A2, exactly one of the
  three outcomes and links each named condition to its definition in
  `application.md`.
- The experiment proposal names all of: question, IDs, both workloads, the
  matching rule, conditions, submission granularity, the user-level controls,
  the background-progress criterion, metrics, the distinguishing observation,
  the recording instruction, limits, results that change a candidate, and the
  dependency on the GPU experiment.
- No `experiments/` directory is created:
  `git status --porcelain experiments` shows nothing.
- `git diff --exit-code -- decision-log.md` exits 0, and the reference-workload
  follow-up appears only as a proposal (grep the section for "propos" and read
  the hits).

**Human review recommended:** the verdict is a judgement the owner should
read and accept or reject; the session only proposes it.

Commit: `Plan.LocalInference P7: verdict, synthesis and proposed decode experiment`

### P8 — Handoff, consistency pass and report

- **`handoff.md`:**
  - Add the local-inference topic to "Where things stand" in one or two
    sentences, linking the synthesis verdict.
  - Add **one concrete next question**: the decode extension framed as a
    question, placed **inside the existing GPU paragraph** as the second half
    of the same GPU session, not as a separate step. It links directly to the
    decode extension's section in `research/local-inference/application.md`.
  - Keep the "Passing the work on" guidance.
  - Do **not** fix the existing link to `reviews/2026-11-30-project-review.md`;
    mention it in the session report only.
- **Final sweep:**
  - Run all common checks across the whole repository.
  - Re-read both topic files for concision against the budgets below.
  - Confirm every backlog ID referenced in `synthesis.md` and the topic notes
    exists, and that every security-row link points at a row whose subject
    matches.
  - `git diff --exit-code <plan-start-commit> -- decision-log.md` exits 0.
- **Session report** (not a file): omitted leads; security cross-links still
  missing and the topic each needs; the link baseline and the known broken
  reviews link; the provisional values the owner should set; and, if any
  conclusion was positive, **draft wording** for the reference-workload
  working-assumption entry (in the report only, not in the decision log) for
  the owner to accept or reject.

**Verification**

- Common checks 1–7, run over all Markdown files.
- `handoff.md` gains exactly one new question, the GPU session remains one
  session, and the question links the decode extension.

Commit: `Plan.LocalInference P8: handoff and consistency pass`

## Common checks

Run from `c:\Users\larsp\src\my-os-research` after each phase. Check 4 starts
in P2; the others run from P1.

1. **Relative links and anchors resolve.** Compare the output with the
   **verified link baseline** recorded before P1. A phase passes when the
   output contains the baseline findings and nothing else. The review's run
   reported two findings: `handoff.md` -> `reviews/2026-11-30-project-review.md`
   (a real missing file) and the security plan's
   `../sources/OS-Research-Seed.md#r05--singularity-software-isolated-processes`
   (the heading exists, so likely a checker defect). The probable cause is
   that Windows PowerShell 5.1 reads UTF-8 files without a byte-order mark as
   the ANSI code page, which garbles the em dash in Seed headings; the
   script below therefore passes `-Encoding UTF8`. If the executor confirms
   or changes the fix, re-record the baseline before P1 and note it in the P1
   commit body. If the script misreports a GitHub heading slug, fix the
   script rather than the notes.

   ```powershell
   function Slug([string]$h) { ($h.Trim().ToLower() -replace '[^\p{L}\p{N} _-]','') -replace ' ','-' }
   Get-ChildItem -Recurse -Filter *.md | Where-Object FullName -notmatch '\\\.git\\' | ForEach-Object {
     $f = $_; $text = Get-Content -Raw -Encoding UTF8 $f.FullName
     foreach ($m in [regex]::Matches($text, '\]\(([^)\s]+)\)|^\[[^\]]+\]:\s*(\S+)', 'Multiline')) {
       $t = if ($m.Groups[1].Success) { $m.Groups[1].Value } else { $m.Groups[2].Value }
       if ($t -match '^(https?|mailto):') { continue }
       $path, $anchor = $t -split '#', 2
       $full = if ($path) { Join-Path $f.DirectoryName $path } else { $f.FullName }
       if (-not (Test-Path $full)) { "$($f.FullName): missing file $t"; continue }
       if ($anchor -and $full -like '*.md') {
         $slugs = Get-Content -Encoding UTF8 $full | Where-Object { $_ -match '^#{1,6}\s' } | ForEach-Object { Slug ($_ -replace '^#+\s+','') }
         if ($anchor -notin $slugs) { "$($f.FullName): missing anchor $t" }
       }
     }
   }
   ```

2. **External links.** Open every external URL added in the phase and confirm
   it reaches the cited document. Prefer DOI links. Vendor documentation pages
   move often; record the retrieval date next to each.
3. **Citation audit.** Read each new paragraph in `research.md`. Every factual
   sentence is covered by a primary-source citation in that paragraph, at
   section, table or figure level where possible, and each quantitative result
   states its conditions. Vendor claims are labelled as such.
4. **Label audit (from P2).** Every new candidate and derived-estimate
   paragraph in `application.md` opens with a bold label:
   `Select-String -Path research\local-inference\application.md -Pattern '^\*\*(Proposed adaptation|Original hypothesis)\.\*\*'`
   and compare the count with the number of such paragraphs.
5. **Content that should not be there:**
   - Durable documents must not cite either plan or its phases. Run over
     every durable file this session creates or changes:

     ```powershell
     $durable = 'research\local-inference\*.md','research-backlog.md','synthesis.md','handoff.md','research\gpu\application.md','research\exokernel\application.md'
     Select-String -Path $durable -Pattern 'TODO|TBD|\?\?\?|Plan\.LocalInference|Plan\.SecurityResearch|\]\([^)]*plans/|^\[[^\]]+\]:\s*\S*plans/|\bP[1-8]\b'
     ```

     It returns nothing. (Before this session, the same search over these
     files outside `plans/` returned nothing, so any hit is new.)
   - `git diff --exit-code -- decision-log.md` exits 0.
   - No angle C or D deep-dive content: those angles keep their map entries
     only.
6. **Backlog coherence.**
   - Every R or I ID mentioned in new or changed text exists in
     `research-backlog.md`, and no ID appears in two rows.
   - No row this session added uses an ID in R25–R32 or I17–I19.
   - Every link to an ID in R25–R32 or I17–I19 points at a row whose subject
     matches the concern cited (read each:
     `Select-String -Path research\local-inference\*.md,synthesis.md -Pattern 'R2[5-9]|R3[0-2]|I1[7-9]'`).
7. **Concision.**
   - `research/local-inference/research.md` stays under about 300 lines and
     `application.md` under about 260: `(Get-Content <file>).Count`.
   - Synthesis additions stay under about 45 lines in total.
   - If a budget is exceeded, tighten first and raise splitting only as an
     owner question.

## Documents this work updates

| Document | Change |
| --- | --- |
| `research/local-inference/research.md` | New: map, workload inputs, GPU arbitration and user-level controls, DNN sharing, weights and KV memory, shipped model services, spell-check baseline, sources |
| `research/local-inference/application.md` | New: headroom and bounds tables, inference-specific table, placement and residency, memory candidates, transfer conditions, A1 and A2 analysis, threat model, spell-check contract, verdict conditions, proposed decode experiment with recording instruction |
| `research-backlog.md` | New rows R33–R37 and I20 (minimums, per the allocation rules), conditional angle-B ID. Links added to R04, R23, R24, I02, I06, I10, I13, I15 |
| `synthesis.md` | New section "Local inference as an OS workload" with B, A1 and A2 conclusions; optional one-line links from three existing sections |
| `handoff.md` | One status sentence; one concrete question inside the GPU paragraph, linking the decode extension |
| `research/gpu/application.md` | One-line link after the first experiment to the decode extension |
| `research/exokernel/application.md` | One-line link from the reclaimable-memory open questions to model memory |
| `plans/2026-11-30-local-inference-research.md` | This plan, committed in P1 |

Not changed:

- `decision-log.md` (see below).
- `sources/OS-Research-Seed.md` (historical).
- `README.md`, whose research-notes list names only Exokernel; this session
  keeps that convention.
- `environment.md`: no new hardware observations. The workload
  characterisation uses the existing inventory and names its assumed budgets.
- `plans/2026-11-30-security-research.md`: not edited and not committed by
  this session.
- No `experiments/` directory or README.

**Decision log.** The session establishes no commitment and adds no entry. If
any conclusion is positive and the owner accepts it, a follow-up owner
decision would add local inference to the reference workloads as a new
working-assumption entry superseding "Target an interactive workstation". The
session names that decision and drafts wording in the session report only.
Any later choice of interface shape or service placement would also be a new
entry, with the argument kept in the synthesis.

## Out of scope

- Implementing or running any experiment, creating `experiments/<name>/`, or
  measuring anything on the development PC.
- Researching angles C and D beyond a map entry and a backlog row.
- Re-researching the security investigation's topics (GPU leftover memory,
  lying hints, user intent, agents as confused deputies).
- Choosing the interface shape or where the model service runs.
- NPU design beyond hardware context.
- Fixing the missing `reviews/2026-11-30-project-review.md` link in
  `handoff.md`, or the checker's suspected false finding on the security
  plan's Seed link.

## Open Questions

Questions the session deliberately leaves open (from the brief). The session
lays out alternatives and evidence; it does not answer them:

1. **What interface applications would use** for inference: a
   capability-level API ("check spelling"), a generic prompt API, or raw
   tensor/graph submission.
2. **Where a shared model service runs:** inside the kernel, as a user-space
   system service, or as a library linked into each application. Linked to
   the synthesis row "Where should policy execute?".

Values the owner should set before the decode experiment runs (provisional
working values are in the plan and labelled as such):

3. **Harm threshold:** renderer p95 frame time more than 10 % above solo and
   above 16.7 ms, possibly changed for a higher-refresh display.
4. **Background-progress criterion:** decode keeps at least 50 % of solo
   tokens/s and at most double solo time-to-first-token; the filter keeps at
   least 50 % of solo throughput. This value was introduced in the revision to
   make "a control works" testable; it was not among the earlier questions.

### Calls made by Claude (open to owner challenge)

These were settled by Claude, not by the owner, and are not owner decisions.
The executor applies them; the owner may overturn any of them.

1. **Run order.** The plan works in either order. Running the security
   session first is recommended so security rows can be linked directly, but
   it is not a precondition.
2. **Harm threshold.** The p95 frame time more than 10 % over solo and above
   16.7 ms is the literature session's provisional working threshold; the
   owner sets the final value before the experiment.
3. **Handoff placement.** The new question goes inside the existing GPU
   paragraph, as the second half of the same GPU session.
4. **No new synthesis row.** The interface and placement questions link the
   existing "Where should policy execute?" row.
5. **Lead IDs for angles C and D.** R36 (learned OS policies) and R37 (agent
   as the OS interface) are kept. R37 cross-links I06 and the security
   investigation's agent and user-intent rows, resolved per topic.
6. **Models.** Three to five openly licensed models of roughly 1–8B
   parameters with published configurations. The owner may substitute
   models he actually uses.
7. **Draft decision wording.** If any conclusion is positive, the session
   report — not the decision log — includes draft wording for the
   reference-workload working-assumption entry, for the owner to accept or
   reject.
