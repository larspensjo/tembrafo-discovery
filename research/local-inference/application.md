# Local inference and the OS

Status: questions framed 2026-11-30; no literature verified yet. This note
holds the scope, questions and leads for the first session. Findings go in
`research.md` once their sources are checked.

The owner expects local LLMs and other neural networks to become a major
workload, and asks whether the OS gains anything by understanding them. One
example is an English spell checker built on an LLM and offered to every
application. The owner is unsure the idea has merit, so the research must be
able to answer "no".

The OS already arbitrates some GPU work: the Windows driver depends on WDDM's
memory manager and scheduler ([GPU findings](../gpu/research.md#what-a-geforce-driver-needs-from-the-os)).
The question is therefore narrower: what does inference need beyond generic
GPU compute and existing OS text services?

## Scope

The owner chose on 2026-11-30 to research two angles together:

- **A — a shared model as a system service.** Applications request
  capabilities such as spell checking, and one copy of the model is managed
  centrally.
- **B — inference as a workload the OS manages.** Any application may run
  its own model, and the OS arbitrates GPU time and memory so that the desktop
  stays smooth.

Two angles get a map entry only: the OS using learned models for its own
policies (R36) and an LLM agent as the user's interface (R37). NPUs are
hardware context only, because the development PC has none. Security topics
already framed in the [security note](../security/application.md) are linked,
not repeated: leftover GPU memory (R26), lying clients (I17) and agents acting
for the user (I18).

## Three conclusions to reach

Each conclusion ends as one of: worth pursuing, not worth it, or worth it only
under named, observable conditions. The threshold values are provisional and
the owner sets them before any experiment.

- **B — does inference need arbitration beyond generic admission and
  placement?** Three conditions must all hold:
  1. Background decode raises the renderer's p95 frame time more than 10%
     above its solo baseline and above 16.7 ms.
  2. No user-level control restores the renderer while decode keeps at least
     50% of its solo tokens/s and at most double its solo time-to-first-token.
  3. A matched image-filter job either stays within the threshold or is
     helped by a control that fails for decode. A named inference property
     explains the difference: weight residency or reload, KV-cache growth,
     memory-bandwidth saturation, or prefill bursts.

  If only conditions 1 and 2 hold, the need is generic and B folds into R24
  and I02. A backlog idea for B is created only if all three hold.
- **A1 — is a shared service worth more than per-application copies?** Only
  if two concurrently used applications would load the same artifact, meaning
  the same weights file, version and quantisation. Either duplicated copies
  exceed the headroom left by a stated foreground budget, or reload after
  eviction exceeds a stated interactive latency. If applications pin different
  models or versions, weight sharing is not worth it.
- **A2 — does the service need any new OS mechanism?** The baseline is a
  user-space service that holds one copy and serves clients over existing IPC.
  It uses file-mapped weights and the platform's GPU scheduling and residency.
  A2 is worth pursuing only if the baseline cannot provide a property that
  matters to a verdict. Examples: charging GPU time and memory to the
  requesting client, ranking one client's request against the renderer,
  reclaiming the service's VRAM without a callback, or reading an
  application's text without a copy.

A1 and A2 stay separate: a positive A1 with a negative A2 means an ordinary
service suffices. If any conclusion is positive, the owner may add local
inference to the reference workloads as a new entry superseding
[Target an interactive workstation](../../decision-log.md#2026-11-30---target-an-interactive-workstation).

## Testing the premise

Characterise three to five openly licensed models of about 1–8 billion
parameters with published configurations. The owner may substitute models
they use. For each model and quantisation, at stated context lengths and at 16-bit
and 8-bit KV-cache precision, estimate the weight bytes, the KV-cache bytes and
an assumed runtime workspace. Report the total headroom required on the GPU
and in RAM.

The [lab inventory](../../environment.md) gives capacity only: an 8 GiB RTX
3070 Ti, 32 GiB of DDR4 and no NPU. The renderer's VRAM footprint is unknown,
so show which rows leave headroom across a labelled range of assumed
footprints. Do not conclude that a model fits alongside a renderer.

Bound decode tokens/s from peak memory bandwidth on the GPU and the CPU.
Bound weight reload from the SSD and PCIe ratings, and state that real
transfers are slower. Show each derivation. Time per token is not the time
the renderer waits; that depends on submission size, preemption and
scheduling, and only the experiment can show it. Name whether each angle
depends on bursty interactive use or on batch work. If no source describes
real usage patterns, say so.

## Angle B: what is already arbitrated

Establish what WDDM already provides before proposing anything. Cover
hardware-accelerated GPU scheduling, compute preemption granularity, priority
classes, video-memory residency, per-process budgets, and the eviction and
offer-and-reclaim interfaces. List which controls an ordinary process can use
and which counters show per-process GPU time and memory. Record what Linux DRM
offers, with kernel versions. Include what NVIDIA documents for Ampere
preemption, and whether MPS or MIG apply to this card.

Then compare research on sharing GPUs with neural-network inference (R34)
against classic interactive GPU scheduling. For each, record the stated goal,
such as datacentre multi-tenancy. Build a table of candidate inference
properties: long decode loops, large resident weights, KV-cache growth, bursty
use and prefill bursts. For each, record what the platform already handles,
what R24 and I02 cover, what the image filter would show too, and what
remains. "Nothing" is an acceptable answer. The preferred outcome is to reuse
the [task model](../gpu/application.md#a-cpugpu-task-model).

Compare placements: resident on the GPU, evicted and reloaded on demand, a
small model on the CPU, or layers split between them (R23). CPU decode still
competes with the renderer's threads and memory bandwidth.

## Model memory as reclaimable memory

Weights are file-backed, reloadable and shareable; regenerating them costs
I/O plus upload. The KV cache can be recomputed; regenerating it costs prefill
time, which grows with context. Both map onto
[I13](../exokernel/application.md#reclaimable-memory-and-regeneration-cost).
For each candidate, say whether existing facilities already provide it to a
user-space service: file mapping, D3D12 offer and reclaim, and shared GPU
allocations. Serving systems share prefixes across requests (R35). Sharing
across applications conflicts with the threat model, so record what refusing
it costs in memory. New relative to existing reclamation questions: memory is
VRAM, and regeneration needs the contended GPU.
[Regeneration cost](../../synthesis.md#reclamation-latency-and-regeneration-cost)

## Angle A: shipped services and the OS boundary

Compare the model services that Apple, Microsoft, Android and Chrome ship
(R33). Cover interface shape, sharing across apps, versioning, permissions,
resource control, hardware requirements and what happened after shipping. Date
every vendor claim.

For each platform and serving system, record the stated goal, such as battery
life, phone storage, NPU use, privacy or server throughput. Where a source
says why another operator adopted it, record that separately; otherwise write
"adoption reason undocumented". Then judge whether the goal holds for a
single-user workstation with a discrete 8 GiB GPU, no NPU and no unified
memory. Battery life and server throughput are
[non-goals](../../decision-log.md#2026-11-30---server-multi-user-and-battery-goals-are-out-of-scope).

Two questions stay open. Where should the service run: in the kernel, as a
user-space service, or as a library in each application? See
[Where should policy execute?](../../synthesis.md#open-architectural-questions),
R04, and the
[default library policy](../../synthesis.md#application-specific-policy-and-system-wide-resource-control).
The seed's [sketch](../../sources/OS-Research-Seed.md#hypothetical-architectural-combination-from-the-initial-discussion)
places an AI engine over a library OS, but it is not a commitment. Which
interface should applications use: a capability-level API such as "check
spelling", a generic prompt API, or raw tensor submission?

Inference-specific threats for a shared service:

- It sees text from every application.
- Shared KV or prefix state can leak one application's text to another.
- One application can steer output that another receives.
- A hostile client can exhaust it.

Candidates: per-client KV isolation, per-client budgets, and receiving
applications that treat output as untrusted data.

## Worked example: spell checking

Compare `NSSpellChecker`, the Windows Spell Checking API and Hunspell with an
LLM checker. Compare cost per check, latency during a typing pause, resident
memory, predictability, and failure modes such as silent rewrites. An
app-facing contract might promise:

- spans and offsets rather than rewritten text;
- a latency bound with a dictionary fallback;
- a model version the app can observe;
- no retention of the app's text;
- defined behaviour when the model is evicted.

For each promise, say whether a user-space service could keep it with existing
facilities. Say whether the example needs B, A1, A2 or none.

## First experiment (proposed)

This extends the [GPU placement experiment](../gpu/application.md#first-experiment)
and runs after its renderer harness exists. It reuses the renderer and
frame-time measurement. The background jobs are a small quantised model
decoding through a runtime with a Vulkan backend, and the existing image
filter as a comparator. Match the filter's tile sizes to decode's GPU time per
submission and its overall GPU busy fraction. Run each job alone and next to
the renderer. Place decode on the GPU, on the CPU or split across both, with
the model resident or reloaded between bursts. Vary prefill batch,
micro-batch and tokens per submission. Apply each user-level control to both
jobs, restricted to controls an ordinary process can use. Record p95 and p99
frame time, tokens/s, time-to-first-token, filter throughput, per-process VRAM
and GPU time, reload time and CPU use. The result decides the three B
conditions above. Its README follows the
[recording rules](../../research-workflow.md#where-to-record-the-work).

## Leads to verify

- Apple Foundation Models framework; Windows AI APIs, Phi Silica and Windows
  ML, including whether "Copilot Runtime" is still current; Android AICore and
  Gemini Nano, and whether a proofreading API exists; Chrome built-in AI
  (Prompt, Summarizer, Writer, Rewriter, Proofreader).
- WDDM scheduling and residency documentation; D3D12 and Vulkan queue
  priorities and their privilege requirements; Windows GPU performance
  counters; Linux DRM scheduler, fdinfo and any device-memory cgroup.
- REEF (OSDI 2022), PipeSwitch and Clockwork (OSDI 2020), Orion (EuroSys
  2024), Paella (SOSP 2023), TimeGraph (ATC 2011) or Gdev (ATC 2012).
- PowerInfer (SOSP 2024); llama.cpp offload, batch options, quantisation and
  Vulkan backend.
- Pope et al., transformer inference scaling (MLSys 2023); GPTQ (ICLR 2023)
  or AWQ (MLSys 2024); model cards for small open models.
- vLLM PagedAttention (SOSP 2023); SGLang RadixAttention (NeurIPS 2024); "LLM
  in a flash" (ACL 2024); cross-process GPU memory sharing.
- KV-cache prompt leakage (NDSS 2025, confirm); Greshake et al. on indirect
  prompt injection (AISec 2023, confirm).
- An evaluation of LLMs on grammatical error correction; a primary source on
  output variation across batch sizes or hardware.
- Map only: LinnOS (OSDI 2020); AIOS (arXiv, check for a venue); NPU
  requirements for Copilot+ PCs.
