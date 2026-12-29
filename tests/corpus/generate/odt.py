"""Writes the model as OpenDocument 1.3 text."""
from model import Node, escape, write_zip

NS = " ".join(
    f'xmlns:{k}="{v}"'
    for k, v in {
        "office": "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
        "style": "urn:oasis:names:tc:opendocument:xmlns:style:1.0",
        "text": "urn:oasis:names:tc:opendocument:xmlns:text:1.0",
        "table": "urn:oasis:names:tc:opendocument:xmlns:table:1.0",
        "draw": "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0",
        "fo": "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0",
        "xlink": "http://www.w3.org/1999/xlink",
        "dc": "http://purl.org/dc/elements/1.1/",
        "svg": "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0",
        "meta": "urn:oasis:names:tc:opendocument:xmlns:meta:1.0",
    }.items()
)
HEAD = '<?xml version="1.0" encoding="UTF-8"?>\n'
ALIGN = {"left": "start", "center": "center", "right": "end", "justify": "justify"}
LEADER = {"dots": ".", "dashes": "-", "line": "_"}
BULLETS = ["•", "◦", "▪"]


def attrs(**kw):
    return "".join(f' {k.replace("__", ":").replace("_", "-")}="{v}"' for k, v in kw.items() if v is not None)


def cm(v):
    return None if v is None else f"{v}cm"


def pt(v):
    return None if v is None else f"{v}pt"


def text_props(r):
    size = pt(r.get("size"))
    font = r.get("font")
    bold = "bold" if r.get("bold") else None
    italic = "italic" if r.get("italic") else None
    a = attrs(
        style__font_name=font, style__font_name_complex=font, style__font_name_asian=font,
        fo__font_size=size, style__font_size_complex=size, style__font_size_asian=size,
        fo__font_weight=bold, style__font_weight_complex=bold, fo__font_style=italic, style__font_style_complex=italic,
        fo__color=f'#{r["color"]}' if r.get("color") else None,
        fo__background_color=f'#{r["highlight"]}' if r.get("highlight") else None,
        fo__font_variant="small-caps" if r.get("smallcaps") else None,
        fo__text_transform="uppercase" if r.get("caps") else None,
        fo__letter_spacing=pt(r.get("spacing")),
        style__text_position={"super": "super 58%", "sub": "sub 58%"}.get(r.get("pos")),
    )
    if u := r.get("underline"):
        style = {"single": "solid", "double": "solid", "dotted": "dotted", "wave": "wave"}[u]
        a += attrs(style__text_underline_style=style, style__text_underline_width="auto",
                   style__text_underline_color="font-color", style__text_underline_type="double" if u == "double" else None)
    if r.get("strike"):
        a += attrs(style__text_line_through_style="solid")
    return f"<style:text-properties{a}/>" if a else ""


def para_props(q):
    line = q.line
    a = attrs(
        fo__text_align=ALIGN.get(q.align), fo__margin_left=cm(q.left), fo__margin_right=cm(q.right),
        fo__text_indent=cm(q.first), fo__margin_top=pt(q.before), fo__margin_bottom=pt(q.after),
        fo__line_height=f"{round(line * 100)}%" if isinstance(line, float) else (pt(line[1]) if line and line[0] == "exact" else None),
        style__line_height_at_least=pt(line[1]) if isinstance(line, tuple) and line[0] == "atleast" else None,
        fo__break_before="page" if q.page_break_before else None,
        fo__keep_with_next="always" if q.keep_next else None,
        fo__border=f"{q.border[0]}pt solid #{q.border[1]}" if q.border else None,
        fo__padding="0.1cm" if q.border else None,
        fo__background_color=f"#{q.shade}" if q.shade else None,
        style__writing_mode="rl-tb" if q.rtl else None,
    )
    inner = ""
    if q.tabs:
        stops = "".join(
            "<style:tab-stop" + attrs(style__position=cm(pos), style__type={"decimal": "char"}.get(kind, kind),
                                      style__char="," if kind == "decimal" else None,
                                      style__leader_style="solid" if leader else None,
                                      style__leader_text=LEADER.get(leader)) + "/>"
            for pos, kind, leader in q.tabs)
        inner = f"<style:tab-stops>{stops}</style:tab-stops>"
    return f"<style:paragraph-properties{a}>{inner}</style:paragraph-properties>" if a or inner else ""


def break_after(blocks):
    """A trailing page break becomes "break before" on the next paragraph: ODF has no break inside one."""
    out, pending = [], False
    for b in blocks:
        if pending:
            b = Node(**{**b.__dict__, "page_break_before": True})
        pending = b.kind == "para" and any(c.kind == "pagebreak" for c in b.content)
        out.append(b)
    return out


class Writer:
    def __init__(self, doc):
        self.doc = doc
        self.auto = {}
        self.media = {}
        self.notes = 0
        self.frames = 0

    def style(self, family, body, parent=None, extra=""):
        """Name of the automatic style with this content, shared when identical."""
        key = (family, body, parent, extra)
        if key not in self.auto:
            self.auto[key] = f"A{len(self.auto) + 1}"
        return self.auto[key]

    def text(self, text):
        out = escape(text).replace("\t", "<text:tab/>").replace("\n", "<text:line-break/>")
        while "  " in out:
            out = out.replace("  ", " <text:s/>")
        return out

    def inline(self, c):
        if c.kind == "run":
            body = text_props(c.props)
            if not body:
                return self.text(c.text)
            return f'<text:span text:style-name="{self.style("text", body)}">{self.text(c.text)}</text:span>'
        if c.kind == "field":
            if c.name == "page":
                return f'<text:page-number text:select-page="current">{c.result}</text:page-number>'
            if c.name == "pages":
                return f"<text:page-count>{c.result}</text:page-count>"
            if c.name == "date":
                return f'<text:date text:fixed="true" text:date-value="2025-03-14">{c.result}</text:date>'
            return f"<text:title>{escape(c.result)}</text:title>"
        if c.kind == "note":
            self.notes += 1
            kind = "endnote" if c.endnote else "footnote"
            body = "".join(self.para(q, "Endnote" if c.endnote else "Footnote") for q in c.paras)
            return (f'<text:note text:id="n{self.notes}" text:note-class="{kind}"><text:note-citation>{self.notes}'
                    f"</text:note-citation><text:note-body>{body}</text:note-body></text:note>")
        if c.kind == "pagebreak":
            return ""
        return self.drawing(c)

    def drawing(self, c):
        self.frames += 1
        a = attrs(draw__name=f"object{self.frames}", svg__width=cm(c.width), svg__height=cm(c.height))
        if c.wrap is None:
            a += ' text:anchor-type="as-char"'
        else:
            wrap = {"square": "parallel", "none": "run-through", "topbottom": "none"}[c.wrap]
            graphic = attrs(style__wrap=wrap, style__number_wrapped_paragraphs="no-limit",
                            style__horizontal_pos="from-left", style__horizontal_rel="paragraph",
                            style__vertical_pos="from-top", style__vertical_rel="paragraph",
                            fo__margin_left="0.2cm", fo__margin_right="0.2cm",
                            fo__border="0.5pt solid #000000" if c.kind == "frame" else None,
                            fo__padding="0.15cm" if c.kind == "frame" else None,
                            draw__fill="none" if c.kind == "frame" else None)
            name = self.style("graphic", f"<style:graphic-properties{graphic}/>")
            a += attrs(draw__style_name=name, text__anchor_type="paragraph", svg__x=cm(c.x), svg__y=cm(c.y))
        if c.kind == "image":
            path = f"Pictures/{c.picture.name}.png"
            self.media[path] = c.picture.data
            inner = f'<draw:image xlink:href="{path}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/>'
        else:
            inner = f'<draw:text-box>{"".join(self.para(q) for q in c.paras)}</draw:text-box>'
        return f"<draw:frame{a}>{inner}</draw:frame>"

    def para(self, q, parent="Standard", master=None):
        parent = q.style or parent
        body = para_props(q)
        extra = attrs(style__master_page_name=master)
        name = self.style("paragraph", body, parent, extra) if body or extra else parent
        inner = "".join(self.inline(c) for c in q.content)
        level = self.doc.styles.get(parent, {}).get("outline") if self.doc.styles else None
        if level:
            return f'<text:h text:style-name="{name}" text:outline-level="{level}">{inner}</text:h>'
        return f'<text:p text:style-name="{name}">{inner}</text:p>'

    def blocks(self, blocks, master=None):
        out, i = [], 0
        blocks = break_after(blocks)
        while i < len(blocks):
            b = blocks[i]
            if b.kind == "table":
                out.append(self.table(b, master))
            elif b.list:
                group = [b]
                while i + 1 < len(blocks) and blocks[i + 1].list and blocks[i + 1].list[0] == b.list[0]:
                    i += 1
                    group.append(blocks[i])
                out.append(self.list(group, b.list[0]))
            else:
                out.append(self.para(b, master=master))
            master, i = None, i + 1
        return "".join(out)

    def list(self, group, name):
        """Nested text:list elements following the level of each paragraph."""
        out, depth = [], 0
        for q in group:
            level = q.list[1] + 1
            if depth >= level:
                out.append("</text:list-item>" + "</text:list></text:list-item>" * (depth - level))
            while depth < level:
                if depth == 0:
                    cont = "" if q.restart else ' text:continue-numbering="true"'
                    out.append(f'<text:list text:style-name="{name}"{cont}>')
                else:
                    out.append("<text:list>")
                depth += 1
                if depth < level:
                    out.append("<text:list-item>")
            start = f' text:start-value="{q.restart}"' if q.restart else ""
            out.append(f"<text:list-item{start}>{self.para(q)}")
            depth = level
        out.append("</text:list-item></text:list>" * depth)
        return "".join(out)

    def table(self, t, master):
        name = self.style("table", f'<style:table-properties style:width="{sum(t.widths)}cm" table:align="left"/>',
                          extra=attrs(style__master_page_name=master))
        cols = "".join(
            f'<table:table-column table:style-name="{self.style("table-column", f"<style:table-column-properties{attrs(style__column_width=cm(w))}/>")}"/>'
            for w in t.widths)
        headers, body = [], []
        for r in t.rows:
            cells = []
            for c in r.cells:
                if c.vmerge == "cont":
                    cells.append("<table:covered-table-cell/>" * (c.span or 1))
                    continue
                props = attrs(fo__border="0.5pt solid #000000" if t.borders is not False else "none",
                              fo__padding_left="0.1cm", fo__padding_right="0.1cm",
                              fo__background_color=f"#{c.shade}" if c.shade else None,
                              style__vertical_align=c.valign)
                style = self.style("table-cell", f"<style:table-cell-properties{props}/>")
                a = attrs(table__style_name=style, table__number_columns_spanned=c.span,
                          table__number_rows_spanned=c.rows)
                cells.append(f"<table:table-cell{a}>{self.blocks(c.blocks)}</table:table-cell>"
                             + "<table:covered-table-cell/>" * ((c.span or 1) - 1))
            height = ""
            if r.height:
                rs = self.style("table-row", f"<style:table-row-properties{attrs(style__min_row_height=cm(r.height))}/>")
                height = f' table:style-name="{rs}"'
            (headers if r.header else body).append(f"<table:table-row{height}>{''.join(cells)}</table:table-row>")
        head = f"<table:table-header-rows>{''.join(headers)}</table:table-header-rows>" if headers else ""
        return f'<table:table table:style-name="{name}">{cols}{head}{"".join(body)}</table:table>'

    def body(self):
        out = []
        for i, s in enumerate(self.doc.sections):
            master = f"M{i}" if i and not s.continuous else None
            if s.columns:
                cols = f'<style:columns fo:column-count="{s.columns}" fo:column-gap="{s.gap or 0.8}cm">'
                cols += '<style:column-sep style:width="0.5pt" style:height="100%"/>' if s.separator else ""
                name = self.style("section", f"<style:section-properties>{cols}</style:columns></style:section-properties>")
                out.append(f'<text:section text:style-name="{name}" text:name="S{i}">{self.blocks(s.blocks, master)}</text:section>')
            else:
                out.append(self.blocks(s.blocks, master))
        return "".join(out)

    def automatic(self):
        out = []
        for (family, body, parent, extra), name in self.auto.items():
            a = attrs(style__name=name, style__family=family, style__parent_style_name=parent)
            out.append(f"<style:style{a}{extra}>{body}</style:style>")
        return "".join(out)


def write(doc, path):
    from odt_styles import styles_xml

    w = Writer(doc)
    body = w.body()
    styles = styles_xml(w)
    content = (f"{HEAD}<office:document-content {NS} office:version=\"1.3\"><office:automatic-styles>{w.automatic()}"
               f"</office:automatic-styles><office:body><office:text>{body}</office:text></office:body></office:document-content>")
    meta = (f'{HEAD}<office:document-meta {NS} office:version="1.3"><office:meta><dc:title>{escape(doc.title or "")}</dc:title>'
            "</office:meta></office:document-meta>")
    files = {"content.xml": "text/xml", "styles.xml": "text/xml", "meta.xml": "text/xml"}
    files.update({m: "image/png" for m in w.media})
    entries = '<manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="application/vnd.oasis.opendocument.text"/>'
    entries += "".join(f'<manifest:file-entry manifest:full-path="{n}" manifest:media-type="{t}"/>' for n, t in files.items())
    manifest = (f'{HEAD}<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" '
                f'manifest:version="1.3">{entries}</manifest:manifest>')
    members = [("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", content), ("styles.xml", styles),
               ("meta.xml", meta), ("META-INF/manifest.xml", manifest), *w.media.items()]
    write_zip(path, members, stored_first="mimetype")
