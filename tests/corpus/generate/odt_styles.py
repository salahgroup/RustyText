"""styles.xml of the ODT writer: defaults, named styles, lists, page layouts and master pages."""
from odt import BULLETS, HEAD, NS, attrs, cm, para_props, text_props

FONTS = ["Liberation Serif", "Liberation Sans", "Liberation Mono", "Carlito", "Caladea", "DejaVu Sans"]


def named(doc):
    from model import Node

    out = []
    for name, s in (doc.styles or {}).items():
        a = attrs(style__name=name, style__family="paragraph", style__parent_style_name=s.get("parent", "Standard"),
                  style__default_outline_level=s.get("outline"), style__next_style_name="Standard")
        out.append(f"<style:style{a}>{para_props(Node(**s.get('para', {})))}{text_props(s.get('run', {}))}</style:style>")
    return "".join(out)


def list_styles(doc):
    out = []
    for name, spec in (doc.lists or {}).items():
        levels = []
        for i in range(9):
            left = 1.27 + 0.635 * i
            props = ('<style:list-level-properties text:list-level-position-and-space-mode="label-alignment">'
                     f'<style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="{left}cm" '
                     f'fo:text-indent="-0.635cm" fo:margin-left="{left}cm"/></style:list-level-properties>')
            if spec == "bullet":
                levels.append(f'<text:list-level-style-bullet text:level="{i + 1}" text:bullet-char="{BULLETS[i % 3]}">'
                              f"{props}</text:list-level-style-bullet>")
            else:
                fmt = ["1", "a", "i"][i % 3]
                levels.append(f'<text:list-level-style-number text:level="{i + 1}" style:num-format="{fmt}" '
                              f'style:num-suffix=".">{props}</text:list-level-style-number>')
        out.append(f'<text:list-style style:name="{name}">{"".join(levels)}</text:list-style>')
    return "".join(out)


def page_layout(i, s):
    width, height = s.size or (21.0, 29.7)
    top, right, bottom, left = s.margins or (2.0, 2.0, 2.0, 2.0)
    header, footer = bool(s.headers), bool(s.footers)
    # ODF margins run to the header, DOCX margins to the body: the header area takes the difference.
    a = attrs(fo__page_width=cm(width), fo__page_height=cm(height), fo__margin_left=cm(left), fo__margin_right=cm(right),
              fo__margin_top=cm(min(top, 1.0) if header else top), fo__margin_bottom=cm(min(bottom, 1.0) if footer else bottom),
              style__print_orientation="landscape" if width > height else "portrait")
    hs = ""
    if header:
        hs += ('<style:header-style><style:header-footer-properties style:dynamic-spacing="false" '
               f'fo:min-height="{round(max(top - 1.0, 0), 3)}cm" fo:margin-bottom="0cm"/></style:header-style>')
    if footer:
        hs += ('<style:footer-style><style:header-footer-properties style:dynamic-spacing="false" '
               f'fo:min-height="{round(max(bottom - 1.0, 0), 3)}cm" fo:margin-top="0cm"/></style:footer-style>')
    return f'<style:page-layout style:name="P{i}"><style:page-layout-properties{a}/>{hs}</style:page-layout>'


def master_page(w, i, s, name):
    parts = []
    for tag, source in (("header", s.headers or {}), ("footer", s.footers or {})):
        for key, suffix in (("default", ""), ("even", "-left"), ("first", "-first")):
            if key in source:
                body = "".join(w.para(q, tag.title()) for q in source[key])
                parts.append(f"<style:{tag}{suffix}>{body}</style:{tag}{suffix}>")
    a = attrs(style__name=name, style__page_layout_name=f"P{i}")
    return f"<style:master-page{a}>{''.join(parts)}</style:master-page>"


def styles_xml(w):
    doc = w.doc
    base = doc.base or {}
    font, size = base.get("font", "Liberation Serif"), base.get("size", 12)
    faces = "".join(f'<style:font-face style:name="{f}" svg:font-family="&apos;{f}&apos;"/>' for f in FONTS)
    default = ('<style:default-style style:family="paragraph"><style:paragraph-properties style:tab-stop-distance="1.25cm" '
               'fo:orphans="2" fo:widows="2"/>' + text_props({"font": font, "size": size}).replace(
                   "<style:text-properties", '<style:text-properties fo:language="fr" fo:country="FR" style:letter-kerning="true"')
               + "</style:default-style>")
    common = "".join(
        f'<style:style style:name="{n}" style:family="paragraph" style:parent-style-name="Standard"/>'
        for n in ("Header", "Footer"))
    notes = "".join(
        f'<style:style style:name="{n}" style:family="paragraph" style:parent-style-name="Standard">'
        '<style:text-properties fo:font-size="10pt" style:font-size-complex="10pt"/></style:style>'
        for n in ("Footnote", "Endnote"))
    config = ('<text:notes-configuration text:note-class="footnote" style:num-format="1" text:start-value="0"/>'
              '<text:notes-configuration text:note-class="endnote" style:num-format="i" text:start-value="0"/>')
    layouts, masters, previous = [], [], None
    for i, s in enumerate(doc.sections):
        if i and s.continuous:
            continue
        layouts.append(page_layout(i, s))
        # LibreOffice starts a document on the master page called Standard.
        name = "Standard" if i == 0 else f"M{i}"
        masters.append(master_page(w, i, s, name))
    header_auto = w.automatic()
    return (f'{HEAD}<office:document-styles {NS} office:version="1.3"><office:font-face-decls>{faces}</office:font-face-decls>'
            f'<office:styles>{default}<style:style style:name="Standard" style:family="paragraph"/>{common}{notes}'
            f"{named(doc)}{list_styles(doc)}{config}</office:styles><office:automatic-styles>{header_auto}{''.join(layouts)}"
            f"</office:automatic-styles><office:master-styles>{''.join(masters)}</office:master-styles></office:document-styles>")
