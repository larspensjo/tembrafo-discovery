# Reader levels

Each page is written for one reader. Pick the level from who the owner names,
not from how hard the topic is. Every level gets the same facts (from the
shared fact sheet). What changes is vocabulary, how numbers and sources are
shown, length and density.

Word counts cover visible text only: not drawings, and not the reference
list (`<ol class="refs">`) or anything marked `data-nocount`. The checker
script warns outside these ranges.

| Level | Reader | Words | Drawings |
|---|---|---|---|
| `lay` | No technical background | 1,200-1,800 | 2-4 pictures |
| `curious` | Tech-literate, not a programmer | 1,500-2,200 | 2-4 pictures or simple diagrams |
| `engineer` | Programmer, not an OS specialist | 2,000-3,000 | 2-4 mechanism diagrams, tables |
| `expert` | OS, security or verification researcher | 2,000-3,500 | Diagrams only where they carry a mechanism; tables |

## lay

**Reader.** Knows the owner is building an operating system. Has no technical
background: knows apps, phones and that computers get hacked, but not what
memory or a processor does.

**Goal.** Understand what the owner is doing, learn one or two real ideas,
and feel why they are exciting.

- **Words.** Plain words only. When a technical name is unavoidable, give
  the plain description first and the name once in parentheses: "a
  gatekeeper chip feature (an IOMMU)". Avoid all other acronyms.
- **Pictures.** Lead with the everyday pictures in `metaphors.md`. One
  full-width scene near the top, then one or two smaller drawings where an
  idea needs to be seen.
- **Numbers.** Few, rounded, each with something a person can feel ("about
  20 person-years of expert work", "a quarter slower"). Keep a range when
  the source has a range.
- **Sources.** None in the text. A footer line says the facts come from the
  original papers, manuals and project documentation in the owner's notes.
- **Structure.** Lead sentence, then what I'm building, the problem, each
  idea as "how it works / exciting idea / catch", what I decided, and a
  cliffhanger.
- **Tone.** Warm and curious. No hype words ("revolutionary", "unhackable").

## curious

**Reader.** Uses computers heavily and reads tech news. Knows words like
processor, memory, driver, encryption and open source. Does not know how an
operating system works inside.

**Goal.** As for `lay`, plus the real names, so the reader could follow a
news article on the topic afterwards.

- **Words.** Pictures still lead, with the real term alongside on first use
  ("walls built into the processor, called memory protection"). A short
  glossary box (five to eight terms) is welcome.
- **Pictures.** As for `lay`; a simple labelled diagram may replace one
  scene.
- **Numbers.** Rounded, with the year and the kind of machine in words ("on
  a 2006 PC", "on Arm test chips").
- **Sources.** Three to six "read more" links to the most readable sources
  among the notes' references: project home pages, overview papers,
  vendor announcements. Not section numbers.
- **Structure.** As for `lay`. One extra paragraph of context per idea is
  fine.

## engineer

**Reader.** A professional programmer, comfortable with pointers, threads,
memory safety, compilers, and Rust or C++. Not an OS or security specialist.

**Goal.** Understand the mechanisms, the trade-offs and the reasoning behind
the owner's decisions well enough to discuss them.

- **Words.** Real terminology throughout. Define OS-specific terms in one
  clause on first use: MMU, page table, address space, system call, DMA,
  IOMMU, IOTLB, capability, TCB, formal verification, refinement.
- **Pictures.** Diagrams of how things work (address spaces, a capability
  being derived and revoked, the DMA path through the IOMMU). An analogy
  may open a section in one line, never in place of the mechanism.
- **Numbers.** Exact as in the notes, with platform, workload and baseline
  in a clause. Say when a number is old or from different hardware than
  the owner's.
- **Sources.** Inline links by short name ("the seL4 TOCS 2014 paper"),
  taken from the reference links in the notes.
- **Evidence.** Say which claims are measured, which are published, and
  which are the owner's inferences or proposals. Light tags on the claims
  whose status matters most; not on every sentence.
- **Structure.** Lead, context, then one section per idea (mechanism, what
  it guarantees, what it costs, what it leaves open), a comparison table,
  the decisions with their reasons and limits, and the next step with what
  it would answer.

## expert

**Reader.** An OS, security or verification researcher who knows
Singularity, seL4, CHERI, IOMMUs and Spectre by name and has read some of
the papers.

**Goal.** See precisely what the owner found, how it bears on the design,
and where the evidence is thin, quickly.

- **Words.** No analogies and no basics. Precise terms, including
  configuration names and theorem or section references where the notes
  have them.
- **Scope.** State the scope and assumptions of every claim: verified
  configuration, hardware, threat model, baseline. Keep the evidence classes
  visible with a small tag per claim: published, measured, vendor claim,
  inference, proposed, decided.
- **Numbers.** Exact, with conditions, and with the comparison the notes
  call relevant (for example, against paged rather than unpaged baselines).
- **Sources.** Cite primary sources with section, table or line references
  as the notes give them, linked.
- **Content.** What was found; what it changes in the candidate design; the
  accepted decisions with their limits and revisit conditions; open
  questions and threats to validity; the next experiment and its verdict
  criterion.
- **Layout.** Dense and scannable: tables, compact diagrams, short
  paragraphs. Do not pad to reach the word range; the lower bound is a
  guide, not a target.
