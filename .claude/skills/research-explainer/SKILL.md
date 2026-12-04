---
name: research-explainer
description: Turns the outcome of a research step in this repository into an illustrated, private web page for a named kind of reader, at one of four levels - lay (no technical background), curious (tech-literate), engineer (a programmer who is not an OS specialist) or expert (an OS or security researcher). Use it whenever the owner wants to explain, describe, present or summarize what a research round, iteration or step found for someone else - a friend, family member, colleague, programmer or researcher - or asks for "a page like the friend page", another explainer, or a lay or expert version, even if the words "explainer" or "page" never appear. Not for the owner's own reading guide at the end of a step, the handoff, research notes, the decision log or commit messages.
---

# Research explainer

Produce one self-contained web page per requested reader level that tells
what a research step found, what the owner decided and what comes next. The
owner uses these after each research iteration, so pages form a series: the
same project, the same look, and (for the first two levels) the same cast of
everyday pictures.

The page is for people other than the owner. Its job is to give an overview,
teach something real and convey why the possibilities are exciting, without
overstating anything. It is not a request for feedback unless the owner asks
for that.

## 1. Settle the request

Read what the owner asked and fill in the rest with defaults. Ask at most one
question, and only for the level, because the level changes everything else.

- **Level**: `lay`, `curious`, `engineer` or `expert`, or a comma-separated
  list. If none is given or implied (a "friend with no technical knowledge"
  is `lay`; "a colleague who programs" is `engineer`), ask with the four
  options. [references/levels.md](references/levels.md) defines each level.
- **Scope**: by default, the research done since the last page in
  [series.md](series.md) at the same level, or else the most recent finished
  step in `handoff.md`. The owner may instead name backlog IDs (R05, I15), a
  topic or a date range.
- **Purpose**: share (default). If the owner wants feedback, end the page
  with two or three specific questions the reader can answer.
- **Language**: English unless the owner names another.
- **Voice**: the owner's first person ("I"). No name, signature or contact
  details unless the owner asks for them.

## 2. Gather the material

Read the notes themselves, not only their headings. The latest round is
often uncommitted, so look at the working tree as well as the history.

- `handoff.md`: "Where things stand", the next step and the candidates.
- `decision-log.md`: entries dated within the scope. Only these are
  decisions; everything else is a finding, a candidate or a proposal.
- `research-backlog.md` rows for the scope IDs, and the topic notes they link
  (`research/<topic>/research.md`, `application.md`, per-system notes).
- Experiment READMEs under `experiments/` for any measurements in scope.
- `synthesis.md` sections the step touched.
- `reviews/`: the owner's reviews of a step. Findings and the fixes made for
  them are in scope when they fall in the period. The review files carry no
  author; the notes call them the owner's review.
- `git log --since=<date>`, `git diff --stat` and `git diff --cached --stat`
  to see what the step changed. While the owner reviews, the staged diff is
  usually the session's work and the unstaged diff the fixes made after the owner's
  review; check the dates in the text rather than assuming.
- [series.md](series.md) and [references/metaphors.md](references/metaphors.md)
  for continuity with earlier pages.

## 3. Write a fact sheet before any prose

Copy [assets/fact-sheet-template.md](assets/fact-sheet-template.md) to
`<scratchpad>/explainers/<date>-<topic>/facts.md`, where `<topic>` is the
`research/` folder name of the step (for example `isolation`). When several
levels are requested, all pages share this one sheet, which keeps them
consistent.

1. **The one sentence** a reader could repeat to someone else.
2. **Findings**, three to six, each with its source and class. Cite sources
   as `file.md#heading` plus a short quoted phrase rather than line numbers,
   because uncommitted notes move while they are edited. Classes: published,
   measured (local measurement), vendor claim, inference (what the notes
   mark *Inference* or hypothesis), proposed, decided.
3. **Numbers** copied exactly from the notes, with their year, hardware,
   workload and baseline. Rounding happens later, per level, and never
   changes what a number means.
4. **Decisions**, quoted from the decision log with their limits and revisit
   conditions.
5. **Corrections**: review findings and the fixes made for them, before and
   after.
6. **What's next**: the proposed next step, marked as proposed unless the
   owner has confirmed it.
7. **Catches**: for every exciting idea, the limit or cost the notes record.

The fact sheet is what keeps a friendly page honest. On the first page in the
series, checking against it caught two errors in the draft: a cost range and
an attribution.

## 4. Plan the page for its level

Follow the level's section of [references/levels.md](references/levels.md)
for vocabulary, numbers, sources, length, drawings and structure. The usual
arc, which each level adapts:

1. The one sentence, in a short lead.
2. What the owner is building: one paragraph for returning readers, and a
   little more if this is the reader's first page.
3. The problem the step addressed.
4. The ideas studied, each with its exciting part and its catch.
5. What the owner decided, and why, in first person ("I chose ..."). If
   the decision log records no rationale, leave the rationale out rather
   than saying so.
6. At `engineer` and `expert`: what a review corrected, as a short
   before/after list or table (under threats to validity at `expert`). At
   `lay` and `curious`, mention a correction only if it changes the story.
7. What is unsolved and comes next: end on the open question, not on a
   summary.

Give each page a short, plain title of two to five words. The level does
not go in the title; `series.md` records it.

For `lay` and `curious`, reuse the pictures in
[references/metaphors.md](references/metaphors.md) so returning readers
recognise them. When a new topic needs a new picture, add it to that file
with what it gets right and where it misleads.

## 5. Design and draw

Load the claude-artifacts tools with ToolSearch only if `guide` and
`publish_files` are not already available. Before writing HTML, call
`guide`: with `intent: "other"` if no artifact has been made this session
(the page is a plain page; don't create it from an artifact type such as a
document), then the `pages`, `design` and `diagrams` topics. Follow their
rules for building and publishing a page. Where the design topic's advice
on palette, ground colour or title length differs from
[references/house-style.md](references/house-style.md), the house style
wins: the owner approved it, and the series should look related.

Start from the example for the level, which shows the structure and CSS
the series already uses:

| Level | Start from |
|---|---|
| `lay`, `curious` | [assets/example-lay.html](assets/example-lay.html) |
| `engineer` | [assets/example-engineer.html](assets/example-engineer.html) |
| `expert` | [assets/example-expert.html](assets/example-expert.html) |

Take the structure and CSS from the examples, never their facts: the
examples describe one past round and may be out of date. Each page gets its
own central picture for its topic.

## 6. Build and check

- Build in the session scratchpad, at
  `<scratchpad>/explainers/<date>-<topic>/<level>/index.html`, next to the
  fact sheet. Never put page source in the repository, which holds research
  only.
- Run the checker and fix every error it reports:
  `python -I .claude/skills/research-explainer/scripts/check_page.py <file> --level <level> --sections`.
  It validates the drawings, cross-references and label sizes on a phone,
  and counts words per section, leaving out reference lists. When the page
  is over its range, cut the section that is longest relative to its
  importance rather than trimming everywhere.
- Reread the finished page against the fact sheet, sentence by sentence.
  `--text` prints the visible text for this. Check numbers, years, names,
  attributions and hedges, and log each fix in the fact sheet's recheck
  log. Fix the page, not the sheet, unless a note turns out to be wrong. If
  a note is wrong or two notes disagree, tell the owner instead of
  correcting the research notes.

## 7. Publish and record

- Publish privately with `publish_files`, giving it a short, plain title and
  the icon `article`. To update an existing page, take its slug from
  `series.md`, read its live source with `read_artifact` (the scratchpad
  copy may be gone), edit, and republish to the same slug.
- Append one row per page to [series.md](series.md). That is the only
  repository file this skill changes besides `metaphors.md`. Do not commit;
  the owner reviews first.

## 8. Report to the owner

Keep it short:

- the link, and that the page stays private until the owner shares it;
- what the page contains, in reading order;
- any claim the recheck corrected or hedged;
- any disagreement between notes found along the way, for the owner to
  settle;
- things to check: view it on a phone (the page cannot be viewed from this
  session), the absence of a signature, and any judgement call worth
  overriding;
- where the page source is, as a full path.

## What goes wrong

- **Overstating.** Every exciting idea gets its catch. Never imply that
  Tembrafo runs, that a design is decided when it is only proposed, or that
  anything is unbreakable.
- **Jargon creep** at `lay` and `curious`: one unexplained acronym costs the
  reader the whole paragraph.
- **Talking down** at `engineer` and `expert`: analogies in place of
  mechanisms waste the reader's time.
- **Unanchored numbers**: a figure without its year or hardware reads as a
  promise about today's machines.
- **Repeating the notes**: the page tells a story about the step; it is not
  a shortened copy of `research.md`.
