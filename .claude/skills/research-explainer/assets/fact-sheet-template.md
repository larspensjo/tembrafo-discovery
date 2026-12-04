# Fact sheet: <topic> (<backlog IDs>)

Scope: what the step covered, with dates. Say which part is committed, which
is staged and which is unstaged, and which review file (if any) applies.
Levels to build from this sheet: <lay, curious, engineer, expert>.

Cite sources as `file.md#heading` plus a short quoted phrase, not line
numbers: uncommitted notes move while they are edited.

## 1. The one sentence

<What a reader could repeat to someone else.>

## 2. Findings

| # | Finding | Class | Source |
|---|---|---|---|
| F1 | | published / measured / vendor claim / inference / proposed / decided | `research/<topic>/x.md#heading` "quoted phrase" |

## 3. Numbers

| Number | Exactly as in the note | Year, hardware, workload, baseline | Source |
|---|---|---|---|
| | | | |

## 4. Decisions

Quote each decision-log entry in scope: the decision, its limits and its
revisit condition. Render it in first person on the page ("I chose ...").
If the log says no rationale was recorded, leave the rationale out rather
than saying so.

## 5. Corrections in scope

Review findings or fixes made during the step, as before -> after with the
review file and finding ID. Pages at `engineer` and `expert` level show
them; `lay` and `curious` pages mention one only if it changes the story.

## 6. What's next

The proposed next step, marked proposed unless the owner confirmed it, and
what it would answer.

## 7. Catches

One line per exciting idea: its cost or limit, with source.

## Recheck log

Claims the page reread corrected or hedged: page wording before -> after,
and the source checked.
