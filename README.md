# Tembrafo-discovery

Tembrafo-discovery is the research repository for **Tembrafo**, a proposed
operating system. The project explores how Tembrafo could manage resources and
expose hardware capabilities. It starts with individual concepts and research
findings, then uses the evidence to develop an architecture and specification.

1. **Exploration.** Document and evaluate operating system concepts while keeping
   architectural choices open.
2. **Synthesis.** Compare how promising concepts can be adapted and combined.
   Check whether their assumptions are compatible and record the evidence
   behind design decisions.
3. **Specification.** Use the findings to define design principles, requirements,
   a high-level architecture, and an implementation roadmap.

Research interests include performance and resource efficiency, resource
management informed by application-specific knowledge, abstractions for modern
hardware, and ways to use Rust to prevent invalid system states. The project
also explores how AI can assist research and development.

Any future operating system implementation will live in a separate repository.

## Research notes

- Start with the [research handoff](handoff.md) for the next experiment or
  literature investigation. The [research backlog](research-backlog.md) is the
  complete index of questions and links each to its notes. Its first entries
  come from the [original seed](sources/OS-Research-Seed.md).
- Topic notes live under `research/<topic>/`: `research.md` holds published
  findings and `application.md` holds candidates, open questions and session
  briefs. Topics so far: [Exokernel](research/exokernel/research.md),
  [SSD storage](research/ssd-storage/research.md),
  [GPU](research/gpu/research.md),
  [isolation](research/isolation/research.md),
  [security](research/security/application.md)
  and [local inference](research/local-inference/application.md).
- Experiments under `experiments/<name>/` hold runnable code and dated results.
  The [lab inventory](environment.md) describes the workstation they run on.
- [Architectural synthesis](synthesis.md) tracks design questions and compares
  candidates as research accumulates. The [decision log](decision-log.md)
  records settled commitments.

The [research workflow](research-workflow.md) explains how findings lead to
design decisions. [AGENTS.md](AGENTS.md) provides research and documentation
guidance.

## Licensing

Tembrafo’s original research notes and diagrams are licensed under CC BY 4.0.
Original source code and code examples, including examples embedded in research
notes, are licensed under the MIT License. Third-party material remains subject
to its original terms. See the [license notice](LICENSE.md).
