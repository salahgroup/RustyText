"""Parts of the DOCX package around the body: sections, styles, numbering, notes and relations."""
from docx import HEAD, NS, Writer, para_props, run_props, twips, val
from model import Node, escape

R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
MAIN = "application/vnd.openxmlformats-officedocument.wordprocessingml."
BULLETS = ["•", "◦", "▪"]


def sect_pr(w, i, s):
    refs = ""
    for tag, source, short in (("header", s.headers or {}, "hdr"), ("footer", s.footers or {}, "ftr")):
        for key, paras in source.items():
            name = f"{tag}{i}{key}"
            body = "".join(w.para(q, tag.title()) for q in paras)
            w.parts.append((name, tag, f"{HEAD}<w:{short} {NS}>{body}</w:{short}>"))
            refs += f'<w:{tag}Reference w:type="{key}" r:id="{name}"/>'
    width, height = s.size or (21.0, 29.7)
    top, right, bottom, left = s.margins or (2.0, 2.0, 2.0, 2.0)
    out = refs + ('<w:type w:val="continuous"/>' if s.continuous else "")
    orient = ' w:orient="landscape"' if width > height else ""
    out += f'<w:pgSz w:w="{twips(width)}" w:h="{twips(height)}"{orient}/>'
    out += (f'<w:pgMar w:top="{twips(top)}" w:right="{twips(right)}" w:bottom="{twips(bottom)}" w:left="{twips(left)}" '
            f'w:header="{twips(min(top, 1.0))}" w:footer="{twips(min(bottom, 1.0))}" w:gutter="0"/>')
    if s.columns:
        sep = ' w:sep="1"' if s.separator else ""
        out += f'<w:cols w:num="{s.columns}" w:space="{twips(s.gap or 0.8)}"{sep}/>'
    if s.headers and "first" in s.headers:
        out += "<w:titlePg/>"
    return f"<w:sectPr>{out}</w:sectPr>"


def body(w):
    out = ""
    sections = w.doc.sections
    for i, s in enumerate(sections):
        sect = sect_pr(w, i, s)
        if i == len(sections) - 1:
            out += w.blocks(s.blocks) + sect
        else:
            out += w.blocks(s.blocks, sect=sect)
    return f"{HEAD}<w:document {NS}><w:body>{out}</w:body></w:document>"


def styles(doc):
    base = doc.base or {}
    font, size = base.get("font", "Liberation Serif"), base.get("size", 12)
    rpr = run_props({"font": font, "size": size}) + '<w:kern w:val="2"/><w:lang w:val="fr-FR"/>'
    out = (f"{HEAD}<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr>{rpr}</w:rPr></w:rPrDefault>"
           '<w:pPrDefault><w:pPr><w:widowControl/></w:pPr></w:pPrDefault></w:docDefaults>'
           '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>')
    named = {"Header": {}, "Footer": {}, "FootnoteText": {"run": {"size": 10}}, "EndnoteText": {"run": {"size": 10}}}
    named.update(doc.styles or {})
    for name, s in named.items():
        level = s.get("outline")
        outline = val("outlineLvl", level - 1) if level else ""
        shown = f"heading {level}" if level and name == f"Heading{level}" else name
        parent = s.get("parent", "Normal")
        out += (f'<w:style w:type="paragraph" w:styleId="{name}"><w:name w:val="{shown}"/><w:basedOn w:val="{parent}"/>'
                f'<w:next w:val="Normal"/><w:pPr>{para_props(Node(**s.get("para", {})))}{outline}</w:pPr>'
                f"<w:rPr>{run_props(s.get('run', {}))}</w:rPr></w:style>")
    return out + "</w:styles>"


def numbering(w):
    out = f"{HEAD}<w:numbering {NS}>"
    for index, spec in enumerate((w.doc.lists or {}).values()):
        out += f'<w:abstractNum w:abstractNumId="{index}">'
        for i in range(9):
            left = 1.27 + 0.635 * i
            fmt = "bullet" if spec == "bullet" else ["decimal", "lowerLetter", "lowerRoman"][i % 3]
            text = BULLETS[i % 3] if spec == "bullet" else f"%{i + 1}."
            out += (f'<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/>'
                    f'<w:lvlJc w:val="left"/><w:pPr><w:ind w:start="{twips(left)}" w:hanging="{twips(0.635)}"/></w:pPr></w:lvl>')
        out += "</w:abstractNum>"
    for key, abstract, restart in w.restarts:
        over = f'<w:lvlOverride w:ilvl="0"><w:startOverride w:val="{restart}"/></w:lvlOverride>' if restart else ""
        out += f'<w:num w:numId="{key}"><w:abstractNumId w:val="{abstract}"/>{over}</w:num>'
    return out + "</w:numbering>"


def notes(w, endnote):
    tag = "endnote" if endnote else "footnote"
    separators = "".join(
        f'<w:{tag} w:type="{kind}" w:id="{i}"><w:p><w:r><w:{kind}/></w:r></w:p></w:{tag}>'
        for i, kind in ((-1, "separator"), (0, "continuationSeparator")))
    return f"{HEAD}<w:{tag}s {NS}>{separators}{''.join(w.notes[endnote])}</w:{tag}s>"


def relations(items):
    inner = "".join(f'<Relationship Id="{i}" Type="{t}" Target="{target}"/>' for i, t, target in items)
    return f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{inner}</Relationships>'


def package(w: Writer):
    """Members of the zip, in a fixed order."""
    document = body(w)
    even = any("even" in (s.headers or {}) or "even" in (s.footers or {}) for s in w.doc.sections)
    settings = (f"{HEAD}<w:settings {NS}>" + ("<w:evenAndOddHeaders/>" if even else "")
                + '<w:defaultTabStop w:val="709"/><w:compat><w:compatSetting w:name="compatibilityMode" '
                'w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>')
    parts = [("styles", "styles", styles(w.doc)), ("settings", "settings", settings)]
    if w.doc.lists:
        parts.append(("numbering", "numbering", numbering(w)))
    for endnote, tag in ((False, "footnotes"), (True, "endnotes")):
        if w.notes[endnote]:
            parts.append((tag, tag, notes(w, endnote)))
    parts += w.parts
    rels = [(name, R + kind, f"{name}.xml") for name, kind, _ in parts]
    rels += [(rid, R + "image", f"media/{pic.name}.png") for rid, pic in w.media.items()]
    types = "".join(f'<Override PartName="/word/{name}.xml" ContentType="{MAIN}{kind}+xml"/>' for name, kind, _ in parts)
    types += f'<Override PartName="/word/document.xml" ContentType="{MAIN}document.main+xml"/>'
    core_type = "application/vnd.openxmlformats-package.core-properties+xml"
    types += f'<Override PartName="/docProps/core.xml" ContentType="{core_type}"/>'
    content_types = (f'{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                     '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                     f'<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>{types}</Types>')
    core = (f'{HEAD}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" '
            f'xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{escape(w.doc.title or "")}</dc:title></cp:coreProperties>')
    root = relations([("rId1", R + "officeDocument", "word/document.xml"),
                      ("rId2", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
                       "docProps/core.xml")])
    members = [("[Content_Types].xml", content_types), ("_rels/.rels", root), ("docProps/core.xml", core),
               ("word/document.xml", document), ("word/_rels/document.xml.rels", relations(rels))]
    members += [(f"word/{name}.xml", xml) for name, _, xml in parts]
    members += [(f"word/media/{pic.name}.png", pic.data) for pic in w.media.values()]
    return members
