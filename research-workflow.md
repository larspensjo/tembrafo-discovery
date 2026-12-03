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
limitations. For I14, record observable facts: lines of code, build or test
iterations, defects caught by the compiler or review, and unsafe blocks. Add
authoring and verification time when observed. Mark missing observations as
unknown. A single assisted run cannot establish time saved. Identify who
verified consequential claims and against which sources. Include subsequent
adoption and maintenance experience when documented.

Keep topic notes under `research/<topic>/`. Use `research.md` for published
findings and `application.md` for project-specific candidates and open questions.
Link the application note to the findings that motivate its candidates. See the
[Exokernel research note](research/exokernel/research.md) and
[application note](research/exokernel/application.md) for an example.

Before a topic has findings, its `application.md` can hold the scope and the
questions. Leads not yet checked go only in a section titled "Leads to
verify". Together with the [handoff](handoff.md) step, this is the session's
brief. Sharpen the questions there rather than in a separate plan file, so
they stay useful after the session.

Use the root [synthesis note](synthesis.md) for cross-topic findings, open
architectural questions, and the reasoning behind decisions. Record settled
outcomes in the [decision log](decision-log.md). Give the specification
deliverables their own files as they become substantial enough to use
independently.

## Finishing a session

Before committing a session's work:

- Check every lead against a primary source before it leaves a "Leads to
  verify" section for findings, candidates or the synthesis. A backlog row may
  name a system still to verify if it links to the note listing that lead.
  Primary sources are the paper, a specification, a CVE record with the
  vendor advisory, or official documentation. News and blogs only help to
  find that source. A vendor page is primary only for the vendor's own
  claims. Leave out a claim you cannot verify instead of hedging it, and list
  omitted leads in the commit message.
- Cite at section, table or figure level where possible. Give the hardware,
  workload and baseline behind each quantitative result. Label preprints and
  workshop papers. Date claims from documentation that changes often, such as
  vendor platform pages.
- Run `pwsh scripts/check-links.ps1`. It lists relative links and heading
  anchors that do not resolve. Fix new findings.
- Every backlog ID a note mentions exists in the
  [research backlog](research-backlog.md). A committed ID is never reused or
  renumbered. The ID names its question. If a named system fails
  verification, change the System column and keep the ID.
- The [decision log](decision-log.md) changes only by appending an accepted
  entry.
- Refresh the [handoff](handoff.md) as its closing section describes.
