# Decision log

Settled commitments for Tembrafo and the reasons for them. It records
outcomes. The evidence and the comparison of alternatives stay in the
[synthesis](synthesis.md) and topic notes, and each entry links to them.
Everything in the synthesis that has no entry here has **proposed** status.

## How to use

- One commitment per entry. Append new entries at the end.
- Never edit a committed entry. Record a reversal or a material refinement as
  a new entry that names the entry it supersedes.
- Two kinds of entry:
  - **Working assumption.** The owner fixes the scope of the research so that
    work can proceed. It needs an owner, a date, and a condition for revisiting
    it when one is known.
  - **Accepted decision.** A design choice the evidence supports. It needs an
    owner, a date, links to the supporting findings, and a condition for
    revisiting it.
- Keep each entry short: the commitment, its limits, and one line of why. Do
  not restate the evidence. Link to it.
- Do not add plans, research-scope choices made for a single session,
  tentative candidates, experiment results, or work summaries. Those belong in
  plans, topic notes, experiment READMEs and Git history.

## Entry template

```md
## YYYY-MM-DD - Short title
Kind: Working assumption | Accepted decision
Owner: Who made the commitment.
Decision: The commitment, in the present tense.
Limits: What it does not cover, or what must not be broken. Optional.
Why: One line.
Revisit when: The evidence or changed assumption that would reopen it.
Refs: Supporting findings, synthesis sections, superseded entries.
```

## 2026-11-30 - Target an interactive workstation
Kind: Working assumption (owner)
Decision: Evaluate candidates for an interactive workstation. Prioritize
foreground latency under background load and report background progress.
Reference workloads include rendering frames during GPU compute, and reading
assets or saving files during a build.
Why: The owner's scope for the evaluation phase. The rationale was not
recorded.
Revisit when: Not recorded.
Refs: [Synthesis](synthesis.md)

## 2026-11-30 - Server, multi-user and battery goals are out of scope
Kind: Working assumption (owner)
Decision: Server throughput as a primary goal, multi-user workloads and laptop
battery life are non-goals for the evaluation phase.
Limits: Background throughput still matters, as a check that foreground latency
was not improved by starving other work.
Why: The owner's scope for the evaluation phase. The rationale was not
recorded.
Revisit when: Not recorded.
Refs: 2026-11-30, Target an interactive workstation.

## 2026-11-30 - Threat model: hostile applications, faulty drivers
Kind: Working assumption (owner)
Decision: Treat applications as potentially hostile and drivers as potentially
faulty. Treat the kernel and device firmware as provisionally trusted.
Limits: Malicious devices, malicious firmware and a compromised build chain are
outside this model.
Why: The owner's scope for the evaluation phase. The rationale was not
recorded.
Revisit when: Not recorded.
Refs: [Open architectural questions](synthesis.md#open-architectural-questions)

## 2026-11-30 - Native programs first, foreign binaries deferred
Kind: Working assumption (owner)
Decision: Start with native programs and source-level APIs. Defer running
foreign binaries.
Why: The owner's scope for the evaluation phase. The rationale was not
recorded.
Revisit when: Not recorded. The synthesis asks which workload would require
foreign OS semantics.
Refs: [Open architectural questions](synthesis.md#open-architectural-questions)

## 2026-11-30 - Experiments start on Windows and in a VM
Kind: Working assumption (owner)
Decision: Start experiments on Windows and in a VM. Defer bare-metal Linux
tests.
Why: The owner's scope for the evaluation phase. The rationale was not
recorded.
Revisit when: Not recorded.
Refs: [Lab inventory](environment.md)
