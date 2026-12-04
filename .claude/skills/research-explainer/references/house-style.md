# House style for the series

The first page, [../assets/example-lay.html](../assets/example-lay.html),
sets the look; [example-engineer.html](../assets/example-engineer.html) and
[example-expert.html](../assets/example-expert.html) carry it to the denser
levels. Copy their tokens and patterns so pages read as one series. Each
page still gets its own central picture for its topic.

The owner approved this look. Where the claude-artifacts design guide
advises otherwise (for example against pale blue grounds, or for very short
titles), this house style wins. The guide's rules on building, accessibility
and publishing still apply.

## Keep across all pages

- **Colour.** An ice-blue ground, deep blue-black ink and one hot pink
  (`#ff2e7e`) reserved for what matters: the thing stopped, the open
  problem, the key in the robot's hand. Use `light-dark()` pairs as in the
  example so the page works in both themes, and set colours for the deep
  band explicitly.
- **Type.** Space Grotesk for headings, Inter for text, from Google Fonts.
- **Drawings.** Flat shapes, no outlines except where a card needs one. The
  structure is drawn in ink; tenants (programs) are simple rounded figures
  in blues; the one pink element carries the point. SVG text uses
  `currentColor` and the `.lbl` and `.ttl` classes. Every drawing has an
  `aria-label` that says what it shows, and a caption that says what to
  notice.
- **Layout.** A title and lead across the top; a full-width scene beneath;
  then bands that alternate between the ground and paper colours; a deep
  band for the open problem at the end; a one-line footer on where the
  facts come from. Columns collapse to one on phones.

## Adapt per level

- `lay` and `curious`: the scene-led layout of the example. Ideas as rows
  of "name / exciting idea / catch".
- `engineer`: the same palette and type, with labelled mechanism diagrams
  in the same flat style, a comparison table, inline source links in the
  accent colour's darker shade (`--pinkink`), and light evidence tags (the
  `.ev` pills in the engineer example) on claims whose status matters.
- `expert`: the same palette and type, denser. Tables for scope and
  evidence, an evidence-tag legend near the top, a tag on every claim, and
  numbered citations in an `<ol class="refs">` list whose items have ids
  (`ref-1` ...) that the text links to. Drop the full-width scene unless a
  diagram earns the space.

Evidence tags use the fact-sheet classes: published, measured, vendor
claim, inference, proposed, decided. Proposed is dashed, inference dotted,
decided solid ink, as in the examples.

## Labelled diagrams on phones

A scene without text (the lay hero) can scale freely. A diagram with labels
cannot: at a 360px screen a 1000-unit-wide drawing shrinks 15px labels to
about 5px. Wrap labelled diagrams so they keep a readable width and scroll
sideways on a phone:

```html
<div class="dg"><svg viewBox="0 0 960 360" ...>...</svg></div>
```

```css
.dg{overflow-x:auto}
.dg svg{display:block;width:100%;height:auto;min-width:640px}
```

Keep labels at 14-16 units in a viewBox of about 960 units, and check that
each label fits inside its box: the checker cannot see overflow. Wrap wide
tables the same way in a `<div class="scroll">`.

## Practical notes

- `<use href="#id">` works across the inline SVGs of one page, so shared
  symbols (a tenant figure, a window) can be defined once in the first
  drawing.
- The checker script catches malformed SVG, dangling `href` and `url()`
  references, and duplicate ids.
