"""Small, known defects. Each one must lower the fidelity score."""
from model import p


def shift(doc):
    """Moves the whole body 2 points to the right and down."""
    two_points = 2 * 2.54 / 72
    for s in doc.sections:
        top, right, bottom, left = s.margins or (2.0, 2.0, 2.0, 2.0)
        s.margins = (top + two_points, right - two_points, bottom - two_points, left + two_points)


def _runs(blocks):
    for q in _paragraphs(blocks):
        for c in q.content:
            if c.kind == "run":
                yield c
            elif c.kind in ("note", "frame"):
                yield from _runs(c.paras)


def _all_blocks(doc):
    for s in doc.sections:
        yield from s.blocks
        for part in (s.headers, s.footers):
            for paras in (part or {}).values():
                yield from paras


def _wrong(family):
    return "Liberation Sans" if family != "Liberation Sans" else "Liberation Serif"


def font(doc):
    """Replaces every font family, default, styled or direct, with another one."""
    base = dict(doc.base or {"size": 12})
    base["font"] = _wrong(base.get("font", "Liberation Serif"))
    doc.base = base
    doc.styles = {name: {**s, "run": {**s.get("run", {}), "font": _wrong(s["run"]["font"])}} if "font" in s.get("run", {}) else s
                  for name, s in (doc.styles or {}).items()}
    for c in _runs(list(_all_blocks(doc))):
        if "font" in c.props:
            c.props = {**c.props, "font": _wrong(c.props["font"])}


def _paragraphs(blocks):
    for b in blocks:
        if b.kind == "table":
            for r in b.rows:
                for c in r.cells:
                    yield from _paragraphs(c.blocks)
        else:
            yield b


def word(doc):
    """Removes one word from the middle of the body."""
    body = [b for s in doc.sections for b in s.blocks]
    runs = [c for c in _runs(body) if c.text.strip()]
    # Table cells may hold a single word each: then that word goes.
    found = [c for c in runs if len(c.text.split()) > 1] or runs
    if not found:
        raise ValueError("no word to remove")
    target = found[len(found) // 2]
    parts = target.text.split(" ")
    real = [i for i, part in enumerate(parts) if part.strip()]
    del parts[real[len(real) // 2]]
    target.text = " ".join(parts)


def page(doc):
    """Adds a page at the end."""
    doc.sections[-1].blocks.append(p("Page en trop.", page_break_before=True))


DEGRADATIONS = {"shift": shift, "font": font, "word": word, "page": page}
