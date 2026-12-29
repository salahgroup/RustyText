"""Run with python3 crates/doc/tests/corpus.py from the workspace root."""

from pathlib import Path

import base64
import os
import subprocess
import sys

out = Path("target/doc-corpus")
out.mkdir(parents=True, exist_ok=True)
lo = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("SOFFICE", "soffice")
names = "office style text table draw fo meta".split()
ns = " ".join(
    f'xmlns:{k}="urn:oasis:names:tc:opendocument:xmlns:{"drawing" if k == "draw" else "xsl-fo-compatible" if k == "fo" else k}:1.0"'
    for k in names
)
ns += ' xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xlink="http://www.w3.org/1999/xlink"'


def save(key, body, styles="", page="", header=""):
    auto = ""
    if "table-cell-properties" in styles:
        auto, styles = styles, ""
    (
        out / f"{key}.fodt"
    ).write_text(f"""<office:document {ns} office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.text">
<office:meta><dc:title>Projet</dc:title><meta:initial-creator>Alice</meta:initial-creator><dc:subject>Essai</dc:subject></office:meta>
<office:styles><style:style style:name="Standard" style:family="paragraph" style:master-page-name="Standard"/>
{styles}</office:styles>
<office:automatic-styles>{auto}<style:page-layout style:name="layout"><style:page-layout-properties fo:page-width="24cm" fo:page-height="18cm" style:print-orientation="landscape" fo:margin="2cm">{page}</style:page-layout-properties></style:page-layout></office:automatic-styles>
<office:master-styles><style:master-page style:name="Standard" style:page-layout-name="layout">{header}</style:master-page></office:master-styles>
<office:body><office:text>{body}</office:text></office:body></office:document>""")


def p(t):
    return f"<text:p>{t}</text:p>"


save("unicode", p("Café € — 中文 العربية 😀"))
save("breaks", p("Un<text:tab/>Deux<text:line-break/>Trois"))
save("empty", p("A") + p("") + p("B"))
for key, props in dict(
    bold='fo:font-weight="bold"',
    italic='fo:font-style="italic"',
    color='fo:color="#236789"',
    size='fo:font-size="19pt"',
    underline='style:text-underline-style="solid"',
    strike='style:text-line-through-style="solid"',
    highlight='fo:background-color="#ffff00"',
    super='style:text-position="super 58%"',
    font='fo:font-family="Liberation Mono"',
).items():
    save(
        key,
        p('é<text:span text:style-name="Accent">Test</text:span>!'),
        f'<style:style style:name="Accent" style:family="text"><style:text-properties {props}/></style:style>',
    )
for key, props in dict(
    center='fo:text-align="center"',
    indent='fo:margin-left="1cm"',
    fill='fo:background-color="#abcdee"',
    border='fo:border="1pt solid #0000ff"',
    spacing='fo:margin-bottom="12pt"',
    tabs="",
).items():
    save(
        key,
        '<text:p text:style-name="Sample">ABC</text:p>',
        f'<style:style style:name="Sample" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties {props}><style:tab-stops><style:tab-stop style:position="3cm" style:type="right"/></style:tab-stops></style:paragraph-properties></style:style>',
    )
for key, level in dict(
    bullets='bullet text:bullet-char="•"',
    numbers='number style:num-format="1" style:num-suffix="."',
    roman='number style:num-format="I" style:num-suffix=")"',
).items():
    save(
        key,
        '<text:list text:style-name="L">'
        + "".join(f"<text:list-item>{p(x)}</text:list-item>" for x in "AB")
        + "</text:list>",
        f'<text:list-style style:name="L"><text:list-level-style-{level} text:level="1"/></text:list-style>',
    )
for key, span in dict(
    grid="", horizontal='table:number-columns-spanned="2"', vertical='table:number-rows-spanned="2"'
).items():

    def row(left, right):
        return (
            "<table:table-row>"
            + "".join(
                f'<table:table-cell table:style-name="T" {span if x == "A" else ""}>{p(x)}</table:table-cell>'
                if x
                else "<table:covered-table-cell/>"
                for x in (left, right)
            )
            + "</table:table-row>"
        )

    save(
        key,
        '<table:table><table:table-column table:number-columns-repeated="2"/>'
        + row("A", "" if key == "horizontal" else "B")
        + row("" if key == "vertical" else "C", "D")
        + "</table:table>"
        + p("Fin"),
        '<style:style style:name="T" style:family="table-cell"><style:table-cell-properties fo:border="1pt solid #ff0000" fo:background-color="#eeeeee"/></style:style>',
    )
save("columns", p("Texte"), page='<style:columns fo:column-count="2" fo:column-gap="1cm"/>')
save(
    "headers",
    p("Centre"),
    header="<style:header>" + p("Haut") + "</style:header><style:footer>" + p("Bas") + "</style:footer>",
)
save("bookmark", p('é<text:bookmark-start text:name="Test"/>cible<text:bookmark-end text:name="Test"/>!'))
save("link", p('é<text:a xlink:type="simple" xlink:href="https://example.org/">site</text:a>!'))
save("field", p('Page <text:page-number text:select-page="current">1</text:page-number>'))
for k in ["footnote", "endnote"]:
    save(
        k,
        p(
            f'A<text:note text:note-class="{k}"><text:note-citation>1</text:note-citation><text:note-body>{p("Note")}</text:note-body></text:note>B'
        ),
    )
save(
    "comment",
    p(
        'A<office:annotation office:name="X"><dc:creator>Alice</dc:creator>'
        + p("Avis")
        + '</office:annotation>B<office:annotation-end office:name="X"/>'
    ),
)
save(
    "revision",
    '<text:tracked-changes><text:changed-region text:id="ct1"><text:insertion><office:change-info><dc:creator>Alice</dc:creator><dc:date>2025-01-02T03:04:00</dc:date></office:change-info></text:insertion></text:changed-region></text:tracked-changes>'
    + p('A<text:change-start text:change-id="ct1"/>B<text:change-end text:change-id="ct1"/>'),
)
images = [
    ("png", "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAAD0lEQVR4nGNkYPjPwMAAAAQKAQHOAd3hAAAAAElFTkSuQmCC"),
    (
        "jpeg",
        "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/2wBDAQkJCQwLDBgNDRgyIRwhMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjL/wAARCAABAAIDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwDxyiiiv3E8w//Z",
    ),
]
for ext in ("emf", "wmf"):
    data = Path(__file__).with_name("rect." + ext).read_bytes()
    images.append((ext, base64.b64encode(data).decode()))
for kind, encoded in images:
    save(
        kind,
        p(
            f'A<draw:frame xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" text:anchor-type="as-char" svg:width="2cm" svg:height="1cm"><draw:image><office:binary-data>{encoded}</office:binary-data></draw:image></draw:frame>B'
        ),
    )
(out / "floating.fodt").write_text(
    (out / "png.fodt")
    .read_text()
    .replace('text:anchor-type="as-char"', 'text:anchor-type="paragraph" svg:x="1cm" svg:y="2cm"')
)
save(
    "sections",
    p("First") + '<text:section text:name="Two" text:style-name="Two">' + p("Middle") + "</text:section>" + p("Last"),
    '<style:style style:name="Two" style:family="section"><style:section-properties><style:columns fo:column-count="2" fo:column-gap="0.5cm"/></style:section-properties></style:style>',
)
subprocess.run(
    [
        lo,
        "-env:UserInstallation=file:///tmp/lo",
        "--headless",
        "--infilter=OpenDocument Text Flat XML",
        "--convert-to",
        "doc:MS Word 97",
        "--outdir",
        out,
        *sorted(out.glob("*.fodt")),
    ],
    check=True,
    timeout=180,
)

# Read the FODTs separately to avoid using the DOC export as its own oracle.
with subprocess.Popen(
    [
        lo,
        "-env:UserInstallation=file:///tmp/lo",
        "--headless",
        "--accept=pipe,name=rt_doc_test;urp;StarOffice.ComponentContext",
    ]
) as writer:
    try:
        subprocess.run([Path(lo).with_name("python"), Path(__file__).with_name("oracle.py")], check=True, timeout=120)
    finally:
        try:
            writer.wait(timeout=5)
        except subprocess.TimeoutExpired:
            writer.kill()
