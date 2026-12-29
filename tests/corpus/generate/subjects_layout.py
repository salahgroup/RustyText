"""Subjects about tables, sections, columns, headers, notes, pictures, floats and fields."""
from model import (PAGE_BREAK, cell, document, endnote, field, footnote, frame, image, p, picture, row, run, section, sentences,
                   simple, table, words)


def table_simple():
    rows = [row(*[f"ligne {i + 1}, colonne {j + 1}" for j in range(4)]) for i in range(6)]
    return simple(p("Un tableau :"), table([4.0] * 4, *rows), p("Après le tableau."))


def table_wrapping():
    rows = [row(sentences(1, i), sentences(3, 10 + i), str(i * 125)) for i in range(5)]
    return simple(table([4.0, 10.0, 2.0], *rows), p("Après."))


def table_shading():
    head = row(cell("Mois", shade="1f4e79"), cell("Recettes", shade="d9e2f3"), cell("Dépenses", shade="fbe4d5"))
    rows = [row(m, str(1200 + i * 35), str(900 + i * 20)) for i, m in enumerate(("janvier", "février", "mars", "avril"))]
    return simple(table([5.0, 4.0, 4.0], head, *rows), p("Sans bordures :", before=18),
                  table([5.0, 4.0, 4.0], *rows, borders=False), p("Fin."))


def table_long():
    head = row("Numéro", "Désignation", "Total", header=True)
    rows = [row(str(i + 1), words(6, i), str(i * 17 % 301)) for i in range(70)]
    return simple(table([2.5, 11.0, 3.0], head, *rows), p("Fin."))


def merge_horizontal():
    rows = [row(cell("Titre sur trois colonnes", span=3, shade="d9d9d9")), row("a", "b", "c"),
            row(cell("deux colonnes", span=2), "f"), row("g", cell("deux autres", span=2))]
    return simple(table([5.0] * 3, *rows), p("Après."))


def merge_vertical():
    rows = [row(cell("Nord", rows=3, valign="middle"), "Lille", "12"), row(cell(vmerge="cont"), "Amiens", "7"),
            row(cell(vmerge="cont"), "Rouen", "9"), row(cell("Sud", rows=2, valign="bottom"), "Nice", "15"),
            row(cell(vmerge="cont"), "Pau", "4")]
    return simple(table([5.0, 5.0, 3.0], *rows), p("Après."))


def merge_valign():
    rows = [row(cell("haut", valign="top"), cell("milieu", valign="middle"), cell("bas", valign="bottom"), sentences(5, 3),
                height=1.5) for _ in range(3)]
    return simple(table([3.0, 3.0, 3.0, 7.0], *rows), p("Après."))


def section_landscape():
    return document(section(p("Page en portrait."), p(sentences(5, 1))),
                    section(p("Page en paysage."), p(sentences(14, 2)), size=(29.7, 21.0)),
                    section(p("Retour au portrait."), p(sentences(5, 3))))


def section_margins():
    return document(section(p(sentences(12, 4)), margins=(4.0, 5.0, 3.0, 5.0)),
                    section(p(sentences(12, 5)), size=(14.8, 21.0), margins=(1.0, 1.0, 1.0, 1.0)))


def section_breaks():
    return simple(p(sentences(3, 6)), p("Avant le saut.", PAGE_BREAK), p(sentences(3, 7), page_break_before=True),
                  p(sentences(3, 8)), p("Troisième saut.", page_break_before=True))


def columns_two():
    body = [p(sentences(6, 400 + i), align="justify", after=6) for i in range(14)]
    return document(section(p("Deux colonnes"), *body, columns=2))


def columns_three():
    body = [p(sentences(5, 500 + i), after=6) for i in range(12)]
    return document(section(p("Titre sur toute la largeur", align="center")),
                    section(*body, columns=3, separator=True, continuous=True),
                    section(p("Fin sur toute la largeur.", align="center"), continuous=True))


def body_pages(seed, count=30):
    return [p(sentences(5, seed + i), after=8) for i in range(count)]


def header_footer():
    return document(section(*body_pages(600), headers={"default": [p("En-tête du document", align="right")]},
                            footers={"default": [p("Pied de page, ", field("page"), " sur ", field("pages", "3"), align="center")]},
                            margins=(2.5, 2.0, 2.5, 2.0)))


def header_first():
    return document(section(*body_pages(700), headers={"default": [p("Suite du rapport")], "first": [p("Première page")]},
                            footers={"default": [p(field("page"), align="right")], "first": [p("confidentiel")]},
                            margins=(2.5, 2.0, 2.5, 2.0)))


def header_even():
    return document(section(*body_pages(800, 45), headers={"default": [p("Page impaire", align="right")], "even": [p("Page paire")]},
                            margins=(2.5, 2.0, 2.5, 2.0)))


def notes_foot():
    blocks = [p(sentences(3, 900 + i), footnote(p(sentences(1 + i % 3, 950 + i))), " " + sentences(1, 970 + i), after=8)
              for i in range(9)]
    return simple(*blocks)


def notes_end():
    blocks = [p(sentences(3, 1000 + i), endnote(p(sentences(2, 1050 + i))), after=8) for i in range(6)]
    return simple(*blocks)


def images_inline():
    a, b = picture("alpha", seed=1), picture("beta", seed=2)
    return simple(p("Avant ", image(a, 2.0, 1.25), " après, dans la ligne."), p(image(a, 8.0, 5.0), align="center", before=10),
                  p(sentences(3, 1)), p(image(b, 4.0, 2.5), " ", image(b, 4.0, 2.5), before=10), p("Fin."))


def images_sizes():
    a = picture("gamma", 120, 120, seed=3)
    return simple(*[p(f"Carré de {s} cm : ", image(a, s, s), after=8) for s in (1.0, 2.0, 3.0, 5.0)])


def float_square():
    a = picture("delta", seed=4)
    first = p(image(a, 6.0, 4.0, wrap="square", x=0.0, y=0.2), sentences(12, 1100), align="justify", after=8)
    second = p(image(a, 5.0, 3.0, wrap="square", x=11.0, y=0.3), sentences(12, 1101), align="justify", after=8)
    return simple(first, second, p(sentences(6, 1102)))


def float_top_bottom():
    a = picture("epsilon", seed=5)
    return simple(p(sentences(4, 1103)), p(image(a, 9.0, 4.0, wrap="topbottom", x=4.0, y=0.5), sentences(8, 1104)),
                  p(image(a, 4.0, 2.5, wrap="none", x=12.0, y=1.0), sentences(8, 1105)), p(sentences(4, 1106)))


def float_frame():
    box = frame([p("Encadré", align="center"), p(words(18, 7))], 5.0, 3.5, wrap="square", x=10.5, y=0.2)
    return simple(p(box, sentences(14, 1107), align="justify", after=8), p(sentences(6, 1108)))


def fields_pages():
    blocks = []
    for i in range(3):
        blocks += [p("Ceci est la page ", field("page", str(i + 1)), " d’un total de ", field("pages", "3"), "."),
                   p(sentences(4, 1200 + i), PAGE_BREAK if i < 2 else run(""))]
    return simple(*blocks)


def fields_info():
    return simple(p("Titre : ", field("title", "Essai des champs")), p("Fait le ", field("date", "14/03/2025"), "."),
                  p(sentences(4, 1300)), title="Essai des champs")


SUBJECTS = {
    "tables": [table_simple, table_wrapping, table_shading, table_long],
    "merges": [merge_horizontal, merge_vertical, merge_valign],
    "sections": [section_landscape, section_margins, section_breaks],
    "columns": [columns_two, columns_three],
    "headers": [header_footer, header_first, header_even],
    "notes": [notes_foot, notes_end],
    "images": [images_inline, images_sizes],
    "floats": [float_square, float_top_bottom, float_frame],
    "fields": [fields_pages, fields_info],
}
