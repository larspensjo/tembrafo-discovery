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

## 2026-12-03 - Assure the kernel core with safe Rust and tests before proof
Kind: Accepted decision (owner)
Decision: Build Tembrafo's kernel core in safe Rust around a small, audited
`unsafe` core. Check the permission rules of the capability layer (derivation,
delegation, revocation, reuse) with automated randomized grant/revoke tests.
Decide later whether to formally prove the permission-tracking part.
Limits: Not seL4-level proof from the start, and not Rust's guarantees alone.
The tests check seL4-style integrity and authority confinement as properties;
they do not establish them as theorems. Does not choose a proof tool and does
not cover DMA, which depends on IOMMU ownership.
Why: The owner chose this from three options after seeing seL4's proof cost
and its x86-64 coverage. The owner's own rationale was not recorded.
Revisit when: The tests find capability-tracking defects they cannot bound,
the capability core stabilizes enough to make proving it affordable, or the
threat model stops trusting the kernel.
Refs: [What R05, R06 and R09 change](research/isolation/application.md#what-r05-r06-and-r09-change) ·
[What the seL4 proofs establish](research/isolation/sel4.md#what-the-proofs-establish) ·
[Outside the verified boundary](research/isolation/sel4.md#outside-the-verified-boundary)

## 2026-12-03 - Two application paths, hardware walls first
Kind: Accepted decision (owner)
Decision: Every Tembrafo application can run as ordinary machine code behind
hardware walls; this compatibility path is built first and stays available to
all apps. Applications use the same interface to the OS whichever isolation
they get, so a second path — apps compiled locally from a checked format and
run without walls for speed — can be added later for apps the owner selects.
Whether to build that second path, which format and checker it uses, and
where its apps run are decided after the boundary probe measures the cost of
walls on the workstation and the side-channel research (R25) reports.
Limits: The second path is a candidate, not a commitment. Apps on it would
rely on the local compiler or verifier as their wall, and their
confidentiality against speculative-execution attacks is unestablished until
R25. It does not change the threat model: applications outside the owner's
selection stay behind walls.
Why: In the owner's words: "This would allow us to get something going
quicker. But still allow for max performance for selected apps."
Revisit when: The boundary probe and R25 report, which settles the second
path, or a reference workload cannot meet its latency goals behind walls.
Refs: [Option D](research/isolation/application.md#option-d-two-application-paths) ·
[Limits of language isolation](research/isolation/research.md#limits-of-language-isolation-against-hostile-code) ·
[Singularity protection domains](research/isolation/singularity.md#where-each-guarantee-comes-from) ·
2026-11-30, Threat model: hostile applications, faulty drivers.

## 2026-12-06 - Maximum performance for selected apps is a research priority
Kind: Working assumption (owner)
Decision: Maximum performance for applications the owner selects is a
priority goal. Research toward it moves to the front of the research order.
That covers the wall-less application path and other mechanisms the
research suggests, such as better memory allocation. Performance is
measured on three kinds of selected application: games and 3D rendering,
local AI inference, and builds and compiles.
Limits: Refines the 2026-12-03 decision on two application paths without
reversing it. Every app can still run behind hardware walls, and that path
is still built first. Whether to build the wall-less path is still decided
after the boundary probe and R25 report. The threat model is unchanged:
apps outside the owner's selection stay behind walls. The workstation
target also stands: foreground latency under background load, with
background progress reported.
Why: In the owner's words: "My goal is to have selected applications
achieve maximum performance, which may require the use of wall-less as well
as other research suggestions (e.g. improved memory allocation strategies)."
Revisit when: The boundary probe and R25 report, or a selected workload
meets its goals behind walls with conventional mechanisms.
Refs: 2026-12-03, Two application paths, hardware walls first (refined) ·
[Option D](research/isolation/application.md#option-d-two-application-paths) ·
2026-11-30, Target an interactive workstation.

## 2026-12-06 - Speculative leaks between wall-less apps are an accepted weakness
Kind: Accepted decision (owner)
Decision: If the wall-less path is built and R25 finds no mitigation whose
cost the owner accepts, the path is built with a documented weakness.
Through Spectre-type speculative execution, a wall-less app may read the
memory of other wall-less apps that share its address space.
Limits: Confidentiality only. Integrity between wall-less apps still rests
on the local compiler or checker. The acceptance covers leaks among
wall-less apps, which the owner selects. It does not cover leaks of the
kernel's or walled apps' secrets. A design that would place wall-less apps
in the kernel's address space returns to the owner. R25 still looks for a
mitigation, and its cost is weighed against the performance goal.
Why: In the owner's words: "I understand the wall-less mechanism may
suffer from vulnerabilities of the Spectre type. Unless it can be
addressed, it should be documented as an accepted weakness."
Revisit when: R25 reports a mitigation whose cost the owner accepts, or a
selected app holds secrets that other selected apps must not read.
Refs: [Limits of language isolation](research/isolation/research.md#limits-of-language-isolation-against-hostile-code) ·
[Option D](research/isolation/application.md#option-d-two-application-paths) ·
[Leaks through shared hardware](research/security/application.md#questions-for-the-deep-angles) ·
2026-12-06, Maximum performance for selected apps is a research priority ·
2026-12-03, Two application paths, hardware walls first.
