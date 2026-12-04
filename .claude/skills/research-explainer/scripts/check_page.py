"""Check an explainer page before publishing.

Usage:
  python -I check_page.py <index.html> [--level lay|curious|engineer|expert]
                          [--sections] [--text]

Errors (exit code 1): malformed inline SVG, dangling href/url() references,
duplicate ids, missing doctype, title or viewport. Warnings: word count
outside the level's range, external scripts, e-mail addresses, leftover
placeholders, drawings without an aria-label, reference entries never cited,
labelled drawings that will shrink below readable size on a phone.

The word count leaves out drawings, <ol class="refs"> reference lists and any
element marked data-nocount. --sections prints words per <section> (and the
header and footer) to make trimming targeted. --text prints the visible text
for a sentence-by-sentence reread against the fact sheet.
"""

import argparse
import html
import re
import sys
import xml.etree.ElementTree as ET

RANGES = {
    "lay": (1200, 1800),
    "curious": (1500, 2200),
    "engineer": (2000, 3000),
    "expert": (2000, 3500),
}
WORDS_PER_MINUTE = 230
PHONE_WIDTH = 360  # CSS px
MIN_LABEL_PX = 9  # rendered label size below which text is unreadable


def strip_uncounted(page: str) -> str:
    page = re.sub(r"<(style|script|svg)\b.*?</\1>", " ", page, flags=re.S | re.I)
    page = re.sub(r'<ol\b[^>]*class="[^"]*\brefs\b[^"]*"[^>]*>.*?</ol>', " ", page, flags=re.S)
    page = re.sub(r"<(\w+)\b[^>]*\bdata-nocount\b[^>]*>.*?</\1>", " ", page, flags=re.S)
    return page


def to_text(fragment: str) -> str:
    fragment = re.sub(r"</(p|h[1-6]|li|tr|figcaption|div|section)>", "\n", fragment, flags=re.I)
    fragment = re.sub(r"<[^>]+>", " ", fragment)
    lines = (" ".join(line.split()) for line in html.unescape(fragment).splitlines())
    return "\n".join(line for line in lines if line)


def word_count(fragment: str) -> int:
    return len(to_text(fragment).split())


def section_counts(page: str):
    body = strip_uncounted(page)
    for tag in ("header", "section", "footer"):
        for match in re.finditer(rf"<{tag}\b[^>]*>(.*?)</{tag}>", body, flags=re.S | re.I):
            inner = match.group(1)
            heading = re.search(r"<h[1-3][^>]*>(.*?)</h[1-3]>", inner, flags=re.S)
            label = to_text(heading.group(1)) if heading else f"<{tag}>"
            yield label[:60], word_count(inner)


def check_label_size(index: int, svg: str, warnings: list) -> None:
    """Warn when a labelled drawing would render its text too small on a phone."""
    if not re.search(r"<text\b", svg):
        return
    opening = svg.split(">", 1)[0]
    view = re.search(r'viewBox="[\d.\-]+ [\d.\-]+ ([\d.]+) [\d.]+"', opening)
    if not view:
        return
    view_width = float(view.group(1))
    sizes = [float(s) for s in re.findall(r"font-size[:=]\s*\"?([\d.]+)", svg)] or [15.0]
    smallest = min(sizes)
    # A drawing inside a .dg wrapper keeps min-width (640px in house style) and scrolls.
    rendered_width = PHONE_WIDTH
    if 'min-width' in svg or getattr(check_label_size, "in_dg", False):
        rendered_width = max(PHONE_WIDTH, 640)
    rendered = smallest * rendered_width / view_width
    if rendered < MIN_LABEL_PX:
        warnings.append(
            f"drawing {index}: labels render at about {rendered:.0f}px on a phone; "
            "wrap it in <div class=\"dg\"> (see house-style.md) or enlarge the labels")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("page")
    parser.add_argument("--level", choices=sorted(RANGES))
    parser.add_argument("--sections", action="store_true", help="words per section")
    parser.add_argument("--text", action="store_true", help="print the visible text")
    args = parser.parse_args()

    with open(args.page, encoding="utf-8") as f:
        page = f.read()

    if args.text:
        body = re.search(r"<body\b[^>]*>(.*)</body>", page, flags=re.S | re.I)
        print(to_text(re.sub(r"<(style|script|svg)\b.*?</\1>", " ",
                             body.group(1) if body else page, flags=re.S | re.I)))
        return 0

    errors, warnings = [], []

    if not page.lstrip().lower().startswith("<!doctype html>"):
        errors.append("page does not start with <!DOCTYPE html>")
    if not re.search(r"<title>[^<]+</title>", page):
        errors.append("missing or empty <title>")
    if 'name="viewport"' not in page:
        errors.append("missing viewport meta tag")

    dg_svgs = set()
    for match in re.finditer(r'<div\b[^>]*class="[^"]*\bdg\b[^"]*"[^>]*>\s*(<svg\b)', page):
        dg_svgs.add(match.start(1))
    svgs = list(re.finditer(r"<svg\b.*?</svg>", page, flags=re.S))
    for i, m in enumerate(svgs, 1):
        svg = m.group(0)
        if "xmlns=" not in svg.split(">", 1)[0]:
            svg = svg.replace("<svg", '<svg xmlns="http://www.w3.org/2000/svg"', 1)
        try:
            ET.fromstring(svg)
        except ET.ParseError as e:
            errors.append(f"drawing {i}: malformed SVG ({e})")
        opening = svg.split(">", 1)[0]
        if "aria-label" not in opening and "aria-hidden" not in opening:
            warnings.append(f"drawing {i}: no aria-label")
        check_label_size.in_dg = m.start() in dg_svgs
        check_label_size(i, svg, warnings)

    ids = re.findall(r'\bid="([^"]+)"', page)
    dupes = sorted({i for i in ids if ids.count(i) > 1})
    if dupes:
        errors.append(f"duplicate ids: {', '.join(dupes)}")
    refs = set(re.findall(r'href="#([^"]+)"', page)) | set(re.findall(r"url\(#([^)]+)\)", page))
    missing = sorted(refs - set(ids))
    if missing:
        errors.append(f"references to missing ids: {', '.join(missing)}")
    refs_list = re.search(r'<ol\b[^>]*class="[^"]*\brefs\b[^"]*"[^>]*>(.*?)</ol>', page, flags=re.S)
    if refs_list:
        entries = re.findall(r'<li\b[^>]*\bid="([^"]+)"', refs_list.group(1))
        uncited = [e for e in entries if e not in refs]
        if uncited:
            warnings.append(f"reference entries never cited: {', '.join(uncited)}")

    for src in re.findall(r'<script[^>]*\bsrc="([^"]+)"', page):
        warnings.append(f"external script: {src}")
    for email in sorted(set(re.findall(r"[\w.+-]+@[\w-]+\.[\w.]+", page))):
        warnings.append(f"e-mail address on the page: {email}")
    for marker in ("TODO", "TBD", "FIXME", "lorem ipsum", "XXX"):
        if marker.lower() in page.lower():
            warnings.append(f"placeholder text: {marker}")

    words = word_count(strip_uncounted(page))
    minutes = words / WORDS_PER_MINUTE
    if args.level:
        low, high = RANGES[args.level]
        if not low <= words <= high:
            warnings.append(f"{words} words is outside the {args.level} range {low}-{high}")

    print(f"words: {words} (about {minutes:.0f} min, reference lists excluded)  "
          f"drawings: {len(svgs)}  tables: {len(re.findall(r'<table', page))}")
    if args.sections:
        for label, count in section_counts(page):
            print(f"  {count:5d}  {label}")
    for w in warnings:
        print(f"warning: {w}")
    for e in errors:
        print(f"error: {e}")
    print("ok" if not errors else f"{len(errors)} error(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
