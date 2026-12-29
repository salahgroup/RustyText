"""Subjects about characters, paragraphs, tabs, lists, styles and scripts."""
from model import p, run, section, sentences, simple, words

HEADINGS = {
    f"Heading{n}": {"outline": n, "para": {"before": 12, "after": 6, "keep_next": True},
                    "run": {"font": "Liberation Sans", "size": size, "bold": True}}
    for n, size in ((1, 18), (2, 15), (3, 13))
}


def fonts_families():
    names = ["Liberation Serif", "Liberation Sans", "Liberation Mono", "Carlito", "Caladea", "DejaVu Sans"]
    return simple(*[p(run(f"{name} : {words(14, i)}", font=name), after=6) for i, name in enumerate(names)])


def fonts_sizes():
    return simple(*[p(run(f"Corps {s} points, {words(5, s)}", size=s), after=4) for s in (8, 9, 10, 11, 12, 14, 18, 24, 36)])


def fonts_weights():
    styles = [{}, {"bold": True}, {"italic": True}, {"bold": True, "italic": True}]
    mixed = [run(words(4, i) + " ", **styles[i % 4]) for i in range(24)]
    return simple(*[p(run(words(12, i), **s), after=6) for i, s in enumerate(styles)], p(*mixed))


def fonts_decorations():
    kinds = [{"underline": u} for u in ("single", "double", "dotted", "wave")] + [{"strike": True}]
    return simple(*[p(run("Souligné ou barré : ", bold=True), run(words(9, i), **k), after=8) for i, k in enumerate(kinds)])


def fonts_colours():
    colours = ["c00000", "008000", "0000c0", "808080", "ff8000"]
    marks = ["ffff00", "00ffff", "c0c0c0"]
    return simple(*[p(run(words(10, i), color=c), after=6) for i, c in enumerate(colours)],
                  *[p(run(words(10, 20 + i), highlight=h), after=6) for i, h in enumerate(marks)])


def fonts_positions():
    return simple(p("Aire : 12 m", run("2", pos="super"), ", eau : H", run("2", pos="sub"), "O, le 1", run("er", pos="super"), " mai."),
                  p(run("Petites Capitales Sur Une Ligne", smallcaps=True), before=10),
                  p(run("tout en majuscules ici", caps=True), before=10),
                  p(run("Lettres espacées de deux points", spacing=2), before=10),
                  p(run("Lettres resserrées d’un demi point", spacing=-0.5), before=10))


def align_basic():
    return simple(*[p(sentences(3, i), align=a, after=10) for i, a in enumerate(("left", "center", "right"))])


def align_justify():
    return simple(*[p(sentences(9, 30 + i), align="justify", after=8) for i in range(3)])


def align_indents():
    return simple(p(sentences(5, 1), first=1.25, after=8), p(sentences(5, 2), left=2.0, first=-1.0, after=8),
                  p(sentences(5, 3), left=3.0, right=3.0, after=8), p(sentences(4, 4), right=5.0))


def align_line_spacing():
    spacings = [1.0, 1.15, 1.5, 2.0, ("exact", 16), ("atleast", 20)]
    return simple(*[p(sentences(4, 40 + i), line=s, after=8) for i, s in enumerate(spacings)])


def align_paragraph_spacing():
    return simple(*[p(sentences(2, 50 + i), before=b, after=a) for i, (b, a) in enumerate(((0, 0), (12, 0), (0, 24), (18, 6), (0, 0)))])


def align_borders():
    return simple(p(sentences(3, 60), border=(0.75, "000000"), after=14), p(sentences(3, 61), shade="d9e2f3", after=14),
                  p(sentences(3, 62), border=(2.0, "c00000"), shade="fff2cc"))


def tabs_default():
    lines = ["a\tb\tc\td", "nom\tâge\tville", "un mot plus long\tensuite\tfin", "\t\t\ttrois tabulations"]
    return simple(*[p(t, after=4) for t in lines])


def tabs_stops():
    stops = [(3.0, "left", None), (8.0, "center", None), (13.0, "right", None), (16.0, "decimal", None)]
    rows = [("Article", "Quantité", "Prix", "3,5"), ("Papier", "12", "48,00", "128,75"), ("Encre noire", "3", "7,20", "1204,5")]
    return simple(*[p("\t" + "\t".join(r), tabs=stops, after=4) for r in rows])


def tabs_leaders():
    out = [p(f"{words(3, i)}\t{i * 7 + 3}", tabs=[(16.0, "right", leader)], after=6)
           for i, leader in enumerate(("dots", "dots", "dashes", "dashes", "line", "line"))]
    return simple(*out)


def lists_bullets():
    items = [p(words(8, i), list=("B", 0)) for i in range(8)]
    return simple(p("Liste à puces :"), *items, p("Fin de la liste."), lists={"B": "bullet"})


def lists_numbered():
    items = [p(sentences(2, 70 + i), list=("N", 0)) for i in range(12)]
    return simple(p("Liste numérotée :"), *items, p("Fin."), lists={"N": "number"})


def lists_multilevel():
    levels = [0, 1, 1, 2, 2, 0, 1, 2, 1, 0]
    items = [p(f"Niveau {level + 1} : {words(5, i)}", list=("N", level)) for i, level in enumerate(levels)]
    bullets = [p(f"Puce {level + 1} : {words(4, 20 + i)}", list=("B", level)) for i, level in enumerate(levels)]
    return simple(*items, p("Puis des puces."), *bullets, p("Fin."), lists={"N": "number", "B": "bullet"})


def lists_restart():
    first = [p(words(6, i), list=("N", 0)) for i in range(3)]
    then = [p(words(6, 10 + i), list=("N", 0)) for i in range(3)]
    again = [p(words(6, 20 + i), list=("N", 0), restart=10 if i == 0 else None) for i in range(3)]
    return simple(*first, p("Une remarque entre deux."), *then, p("Nouveau départ à dix."), *again, p("Fin."), lists={"N": "number"})


def styles_headings():
    blocks = []
    for i in range(3):
        blocks += [p(f"Chapitre {i + 1}", style="Heading1"), p(sentences(3, 80 + i)),
                   p(f"Partie {i + 1}.1", style="Heading2"), p(sentences(2, 90 + i)),
                   p(f"Détail {i + 1}.1.1", style="Heading3"), p(sentences(2, 95 + i))]
    return simple(*blocks, styles=HEADINGS)


def styles_inheritance():
    styles = {
        "Base": {"para": {"after": 10, "left": 1.0}, "run": {"font": "Carlito", "size": 13}},
        "Derived": {"parent": "Base", "run": {"italic": True, "color": "1f4e79"}},
        "Deeper": {"parent": "Derived", "para": {"left": 3.0, "align": "justify"}, "run": {"size": 10}},
    }
    blocks = [p(sentences(4, 100 + i), style=name) for i, name in enumerate(("Base", "Derived", "Deeper"))]
    blocks.append(p("Direct sur un style : ", run("gras et grand", bold=True, size=18), " puis la suite.", style="Derived"))
    return simple(*blocks, styles=styles)


def rtl_hebrew():
    text = "שלום עולם, זהו משפט קצר בעברית לבדיקת הכיוון מימין לשמאל."
    return simple(*[p(run(" ".join([text] * n), font="DejaVu Sans"), rtl=True, align="right", after=10) for n in (1, 2, 4)])


def rtl_arabic():
    text = "مرحبا بالعالم، هذه جملة قصيرة باللغة العربية لاختبار الاتجاه من اليمين إلى اليسار."
    return simple(*[p(run(" ".join([text] * n), font="DejaVu Sans"), rtl=True, align="right", after=10) for n in (1, 2, 3)])


def rtl_mixed():
    return simple(p(run("Le mot שלום signifie paix, et le mot سلام aussi, dans une phrase en français.", font="DejaVu Sans"), after=10),
                  p(run("כתובת: RustyText 2025, עמוד 12 מתוך 40.", font="DejaVu Sans"), rtl=True, align="right"))


def long_pages():
    return document_of([p(sentences(6, 200 + i), align="justify", after=8) for i in range(38)])


def long_breaks():
    blocks = []
    for i in range(16):
        blocks.append(p(f"Section {i + 1}", style="Heading2"))
        blocks += [p(sentences(3 + (i * 3 + j) % 6, 300 + i * 5 + j), after=6) for j in range(3)]
    return simple(*blocks, styles=HEADINGS)


def document_of(blocks):
    from model import document
    return document(section(*blocks))


SUBJECTS = {
    "fonts": [fonts_families, fonts_sizes, fonts_weights, fonts_decorations, fonts_colours, fonts_positions],
    "alignment": [align_basic, align_justify, align_indents, align_line_spacing, align_paragraph_spacing, align_borders],
    "tabs": [tabs_default, tabs_stops, tabs_leaders],
    "lists": [lists_bullets, lists_numbered, lists_multilevel, lists_restart],
    "styles": [styles_headings, styles_inheritance],
    "rtl": [rtl_hebrew, rtl_arabic, rtl_mixed],
    "long": [long_pages, long_breaks],
}
