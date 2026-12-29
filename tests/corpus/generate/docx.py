"""Writes the model as WordprocessingML (ECMA-376)."""
from model import Node, escape, write_zip

NS = " ".join(
    f'xmlns:{k}="{v}"'
    for k, v in {
        "w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
        "r": "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
        "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
        "a": "http://schemas.openxmlformats.org/drawingml/2006/main",
        "pic": "http://schemas.openxmlformats.org/drawingml/2006/picture",
        "wps": "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
    }.items()
)
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
ALIGN = {"left": "start", "center": "center", "right": "end", "justify": "both"}
LEADER = {"dots": "dot", "dashes": "hyphen", "line": "underscore"}
TAB = {"left": "left", "center": "center", "right": "right", "decimal": "decimal"}


def twips(cm):
    return round(cm * 1440 / 2.54)


def emu(cm):
    return round(cm * 360000)


def val(tag, v):
    return "" if v is None else f'<w:{tag} w:val="{v}"/>'


def run_props(r):
    out = ""
    if f := r.get("font"):
        out += f'<w:rFonts w:ascii="{f}" w:hAnsi="{f}" w:cs="{f}" w:eastAsia="{f}"/>'
    if r.get("bold"):
        out += "<w:b/><w:bCs/>"
    if r.get("italic"):
        out += "<w:i/><w:iCs/>"
    out += "<w:caps/>" if r.get("caps") else ""
    out += "<w:smallCaps/>" if r.get("smallcaps") else ""
    out += "<w:strike/>" if r.get("strike") else ""
    out += val("color", r.get("color"))
    if r.get("spacing") is not None:
        out += val("spacing", round(r["spacing"] * 20))
    if size := r.get("size"):
        out += val("sz", round(size * 2)) + val("szCs", round(size * 2))
    out += val("u", {"single": "single", "double": "double", "dotted": "dotted", "wave": "wave"}.get(r.get("underline")))
    if h := r.get("highlight"):
        out += f'<w:shd w:val="clear" w:color="auto" w:fill="{h}"/>'
    out += val("vertAlign", {"super": "superscript", "sub": "subscript"}.get(r.get("pos")))
    return out


def para_props(q, style=None):
    """Children in the order of the schema (CT_PPr)."""
    out = val("pStyle", style)
    out += "<w:keepNext/>" if q.keep_next else ""
    out += "<w:pageBreakBefore/>" if q.page_break_before else ""
    if q.list:
        out += f'<w:numPr><w:ilvl w:val="{q.list[1]}"/><w:numId w:val="{q.num}"/></w:numPr>'
    if q.border:
        side = f'w:val="single" w:sz="{round(q.border[0] * 8)}" w:space="3" w:color="{q.border[1]}"'
        out += "<w:pBdr>" + "".join(f"<w:{s} {side}/>" for s in ("top", "left", "bottom", "right")) + "</w:pBdr>"
    if q.shade:
        out += f'<w:shd w:val="clear" w:color="auto" w:fill="{q.shade}"/>'
    if q.tabs:
        stops = "".join(
            f'<w:tab w:val="{TAB[kind]}"' + (f' w:leader="{LEADER[leader]}"' if leader else "") + f' w:pos="{twips(pos)}"/>'
            for pos, kind, leader in q.tabs)
        out += f"<w:tabs>{stops}</w:tabs>"
    out += "<w:bidi/>" if q.rtl else ""
    spacing = ""
    if q.before is not None:
        spacing += f' w:before="{round(q.before * 20)}"'
    if q.after is not None:
        spacing += f' w:after="{round(q.after * 20)}"'
    if isinstance(q.line, float):
        spacing += f' w:line="{round(q.line * 240)}" w:lineRule="auto"'
    elif q.line:
        rule = {"exact": "exact", "atleast": "atLeast"}[q.line[0]]
        spacing += f' w:line="{round(q.line[1] * 20)}" w:lineRule="{rule}"'
    out += f"<w:spacing{spacing}/>" if spacing else ""
    ind = ""
    if q.left is not None:
        ind += f' w:start="{twips(q.left)}"'
    if q.right is not None:
        ind += f' w:end="{twips(q.right)}"'
    if q.first is not None:
        ind += f' w:firstLine="{twips(q.first)}"' if q.first >= 0 else f' w:hanging="{twips(-q.first)}"'
    out += f"<w:ind{ind}/>" if ind else ""
    align = q.align
    if q.rtl and align in ("left", "right"):
        align = "right" if align == "left" else "left"
    out += val("jc", ALIGN.get(align))
    return out


def text_runs(text, props, rtl=False):
    props = props + ("<w:rtl/>" if rtl else "")
    rpr = f"<w:rPr>{props}</w:rPr>" if props else ""
    out, buffer = "", ""

    def flush():
        nonlocal out, buffer
        if buffer:
            out += f'<w:t xml:space="preserve">{escape(buffer)}</w:t>'
        buffer = ""

    for c in text:
        if c in "\t\n":
            flush()
            out += "<w:tab/>" if c == "\t" else "<w:br/>"
        else:
            buffer += c
    flush()
    return f"<w:r>{rpr}{out}</w:r>"


class Writer:
    def __init__(self, doc):
        self.doc = doc
        self.notes = {False: [], True: []}
        self.media = {}
        self.parts = []
        self.drawings = 0
        self.nums = {}
        self.restarts = []

    def num(self, q):
        """numId of a list paragraph; a restart makes a new instance."""
        name = q.list[0]
        if q.restart:
            key = len(self.nums) + 1
            self.restarts.append((key, list(self.doc.lists).index(name), q.restart))
            self.nums[(name, key)] = key
            self.nums[name] = key
        elif name not in self.nums:
            key = len(self.nums) + 1
            self.restarts.append((key, list(self.doc.lists).index(name), None))
            self.nums[name] = key
        return self.nums[name]

    def inline(self, c, rtl=False):
        if c.kind == "run":
            return text_runs(c.text, run_props(c.props), rtl)
        if c.kind == "field":
            code = {"page": "PAGE", "pages": "NUMPAGES", "date": 'DATE \\@ "dd/MM/yyyy" \\!', "title": "TITLE"}[c.name]
            lock = ' w:fldLock="true"' if c.name == "date" else ""
            return f'<w:fldSimple w:instr=" {escape(code)} "{lock}>{text_runs(c.result, "")}</w:fldSimple>'
        if c.kind == "note":
            notes = self.notes[c.endnote]
            number = len(notes) + 1
            tag = "endnote" if c.endnote else "footnote"
            mark = f'<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{tag}Ref/></w:r>' + text_runs(" ", "")
            body = [self.para(q, "EndnoteText" if c.endnote else "FootnoteText", mark if i == 0 else "")
                    for i, q in enumerate(c.paras)]
            notes.append(f'<w:{tag} w:id="{number}">{"".join(body)}</w:{tag}>')
            return f'<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{tag}Reference w:id="{number}"/></w:r>'
        if c.kind == "pagebreak":
            return '<w:r><w:br w:type="page"/></w:r>'
        return f"<w:r><w:drawing>{self.drawing(c)}</w:drawing></w:r>"

    def graphic(self, c):
        size = f'<a:xfrm><a:off x="0" y="0"/><a:ext cx="{emu(c.width)}" cy="{emu(c.height)}"/></a:xfrm>'
        geom = '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
        if c.kind == "image":
            rid = f"img{c.picture.name}"
            self.media[rid] = c.picture
            uri = "http://schemas.openxmlformats.org/drawingml/2006/picture"
            inner = (f'<pic:pic><pic:nvPicPr><pic:cNvPr id="{self.drawings}" name="{c.picture.name}"/><pic:cNvPicPr/></pic:nvPicPr>'
                     f'<pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>'
                     f"<pic:spPr>{size}{geom}</pic:spPr></pic:pic>")
        else:
            uri = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
            body = "".join(self.para(q) for q in c.paras)
            inner = (f'<wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr>{size}{geom}<a:ln w="6350"><a:solidFill>'
                     f'<a:srgbClr val="000000"/></a:solidFill></a:ln></wps:spPr><wps:txbx><w:txbxContent>{body}'
                     '</w:txbxContent></wps:txbx><wps:bodyPr lIns="54000" tIns="54000" rIns="54000" bIns="54000"/></wps:wsp>')
        return f'<a:graphic><a:graphicData uri="{uri}">{inner}</a:graphicData></a:graphic>'

    def drawing(self, c):
        self.drawings += 1
        ident = self.drawings
        extent = f'<wp:extent cx="{emu(c.width)}" cy="{emu(c.height)}"/>'
        props = f'<wp:docPr id="{ident}" name="object{ident}"/>'
        if c.wrap is None:
            return f"<wp:inline>{extent}{props}{self.graphic(c)}</wp:inline>"
        wrap = {"square": '<wp:wrapSquare wrapText="bothSides"/>', "none": "<wp:wrapNone/>",
                "topbottom": "<wp:wrapTopAndBottom/>"}[c.wrap]
        gap = emu(0.2)
        return (f'<wp:anchor distT="0" distB="0" distL="{gap}" distR="{gap}" simplePos="0" relativeHeight="{ident}" '
                'behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>'
                f'<wp:positionH relativeFrom="column"><wp:posOffset>{emu(c.x)}</wp:posOffset></wp:positionH>'
                f'<wp:positionV relativeFrom="paragraph"><wp:posOffset>{emu(c.y)}</wp:posOffset></wp:positionV>'
                f"{extent}{wrap}{props}{self.graphic(c)}</wp:anchor>")

    def para(self, q, style=None, lead="", sect=""):
        if q.list:
            q = Node(**{**q.__dict__, "num": self.num(q)})
        props = para_props(q, q.style or style) + sect
        inner = lead + "".join(self.inline(c, q.rtl) for c in q.content)
        return f"<w:p>{f'<w:pPr>{props}</w:pPr>' if props else ''}{inner}</w:p>"

    def table(self, t):
        borders = ""
        if t.borders is not False:
            side = 'w:val="single" w:sz="4" w:space="0" w:color="000000"'
            borders = "<w:tblBorders>" + "".join(
                f"<w:{s} {side}/>" for s in ("top", "start", "bottom", "end", "insideH", "insideV")) + "</w:tblBorders>"
        margin = f'<w:start w:w="{twips(0.1)}" w:type="dxa"/><w:end w:w="{twips(0.1)}" w:type="dxa"/>'
        out = (f'<w:tbl><w:tblPr><w:tblW w:w="{twips(sum(t.widths))}" w:type="dxa"/>{borders}'
               f'<w:tblLayout w:type="fixed"/><w:tblCellMar>{margin}</w:tblCellMar></w:tblPr><w:tblGrid>')
        out += "".join(f'<w:gridCol w:w="{twips(w)}"/>' for w in t.widths) + "</w:tblGrid>"
        for r in t.rows:
            trpr = "<w:tblHeader/>" if r.header else ""
            trpr += val("trHeight", twips(r.height)) if r.height else ""
            out += "<w:tr>" + (f"<w:trPr>{trpr}</w:trPr>" if trpr else "")
            column = 0
            for c in r.cells:
                span = c.span or 1
                width = sum(t.widths[column:column + span])
                column += span
                tc = f'<w:tcW w:w="{twips(width)}" w:type="dxa"/>'
                tc += val("gridSpan", c.span)
                if c.vmerge or c.rows:
                    tc += val("vMerge", "continue" if c.vmerge == "cont" else "restart")
                if c.shade:
                    tc += f'<w:shd w:val="clear" w:color="auto" w:fill="{c.shade}"/>'
                tc += val("vAlign", {"middle": "center", "bottom": "bottom"}.get(c.valign))
                out += f"<w:tc><w:tcPr>{tc}</w:tcPr>{self.blocks(c.blocks)}</w:tc>"
            out += "</w:tr>"
        return out + "</w:tbl>"

    def blocks(self, blocks, sect=""):
        out = "".join(self.table(b) if b.kind == "table" else self.para(b) for b in blocks[:-1])
        last = blocks[-1]
        return out + (self.table(last) if last.kind == "table" else self.para(last, sect=sect))


def write(doc, path):
    from docx_parts import package

    w = Writer(doc)
    write_zip(path, package(w))
