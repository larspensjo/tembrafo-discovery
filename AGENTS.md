# Research guidance

Keep this repository focused on research and architectural discovery. Use small,
isolated experiments to answer specific research questions. Keep OS implementation
in a separate repository.

When asked to continue from the last session, start with [handoff.md](handoff.md).
For a named topic, use the [research backlog](research-backlog.md) to find prior work.

Save actionable findings in `review/`. Review documents are temporary. Delete
each one after its findings have been analyzed.

## Exploration

- Evaluate concepts on their own merits before combining them. Treat conventional
  OS designs as candidates and keep architectural choices open as evidence
  accumulates.
- Record the problem each concept addresses, how it works, what the original
  research demonstrated, and its assumptions, limitations, trade-offs, and open
  questions.
- Where relevant, examine how modern hardware, Rust, and current development
  techniques could change those trade-offs. Treat claims about the effect of
  AI-assisted development on implementation and verification effort as hypotheses.
- Where sources document later adoption or maintenance, record that outcome
  and the conditions that helped or limited deployment.

## Synthesis and specification

- Look for recurring principles, promising combinations, and conflicts. Check
  whether the assumptions and invariants of candidate concepts are compatible.
- [decision-log.md](decision-log.md) is append-only and holds settled
  commitments: owner working assumptions and accepted decisions. An entry
  states the commitment, its limits, one line of why and a revisit condition,
  and links to its evidence instead of restating it. A committed entry is
  never edited. A new entry supersedes it and names it. Plans, research-scope
  choices for a single session, and candidates stay out.
- Record the evidence and trade-offs behind accepted design decisions. Trace
  design principles, requirements, high-level design choices, and roadmap
  milestones back to the findings that support them.

## Research notes

- Keep runnable work in `experiments/<name>/`. Include a README with the
  question, backlog ID, hardware, software, command, dated results and limits.
  Link the result from its topic note. Repository MIT terms cover original code.

- Cite original sources where available. Distinguish published findings and local
  measurements from proposed adaptations, original ideas, and hypotheses.
  Identify accepted design decisions explicitly.
- Record relevant hardware, workloads, and measurement conditions for experiments.
  Verify AI-assisted claims against sources or measurements.
- Keep topic notes concise under `research/<topic>/`. Use `research.md` for
  findings and `application.md` for project-specific candidates. Record
  project-wide synthesis in `synthesis.md` at the repository root and settled
  commitments in `decision-log.md`.
  Add structure when the volume or shape of the research warrants it.
