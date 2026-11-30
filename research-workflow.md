# Research and Design Workflow

Exploration, synthesis, and specification can inform one another as evidence
accumulates. A conflict in synthesis may send a topic back to exploration, and
an experiment may change which candidates are worth pursuing. See
[AGENTS.md](AGENTS.md) for the project’s research and documentation guidance.

```mermaid
flowchart TD
    R[Exploration of existing work] --> C[Explore project-specific candidates]
    C --> S[Synthesis]
    C --> E[Experiments and further research]
    S --> E
    S -->|Gaps or conflicts| R
    E -->|New evidence| R
    E --> C
    E --> S
    S --> P[Specification]
```

## Exploration

Start by understanding the problem a concept addressed, how it works, and
what the original research demonstrated under its assumptions and conditions.
Record limitations and open questions even if the concept has no immediate
application to the project.

For a candidate adaptation or original idea, link to the findings that
inspired it where applicable. Explain which problem it might address, how it
could work, what benefit you expect, and what trade-offs or assumptions come
with it. Preserve plausible alternatives and cross-reference related ideas
when their relationship is known.

When an assumption matters to a design choice, frame it as a question that
further reading or a small experiment can answer. Record the result with the
candidate and update its rationale where the evidence changes it.

## Synthesis

Compare candidates across topics. Look for shared principles and useful
combinations, then check whether their assumptions, invariants, and resource
demands are compatible. Record conflicts, alternatives, and questions that
could change the comparison.

When a choice is settled, keep the argument in the synthesis: the
alternatives considered and why the evidence supports the outcome, with links
to findings, candidate notes or experiment results. Record the outcome in the
[decision log](decision-log.md), following its template. The entry states
what was accepted, deferred or rejected and what would justify revisiting it.
Supersede an entry with a new one. Never edit an existing entry.

## Specification

Use the synthesis record to derive design principles, requirements, a
high-level architecture, and a roadmap. Connect each requirement and major
design choice to its supporting findings. Use the roadmap to plan how to
resolve remaining uncertainties, validate the design, and sequence a future
implementation.

## Where to record the work

Place code and reproduction instructions in `experiments/<name>/`. Record
the question, backlog IDs, hardware, software, date, command, results and
limitations. For I14, record observed authoring and verification time when
available, review defects and any unsafe Rust. Mark missing observations as
unknown. A single assisted run cannot establish time saved. Identify who
verified consequential claims and against which sources. Include subsequent
adoption and maintenance experience when documented.

Keep topic notes under `research/<topic>/`. Use `research.md` for published
findings and `application.md` for project-specific candidates and open questions.
Link the application note to the findings that motivate its candidates. See the
[Exokernel research note](research/exokernel/research.md) and
[application note](research/exokernel/application.md) for an example.

Use the root [synthesis note](synthesis.md) for cross-topic findings, open
architectural questions, and the reasoning behind decisions. Record settled
outcomes in the [decision log](decision-log.md). Give the specification
deliverables their own files as they become substantial enough to use
independently.
