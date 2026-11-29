# Operating System Research

This project explores how a modern operating system could manage resources and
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
  literature investigation. The [research backlog](research-backlog.md) indexes
  the questions from the [original seed](sources/OS-Research-Seed.md).
- Exokernel [research](research/exokernel/research.md) covers the original
  prototypes. The [application note](research/exokernel/application.md) covers
  candidate adaptations and open questions.
- [Architectural synthesis](synthesis.md) tracks design questions and compares
  candidates as research accumulates.

The [research workflow](research-workflow.md) explains how findings lead to
design decisions. [AGENTS.md](AGENTS.md) provides research and documentation
guidance.
