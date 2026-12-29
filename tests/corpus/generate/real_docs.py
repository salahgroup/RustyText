"""Complete documents mixing many features: letter, résumé, report, thesis and invoice. All text is made up."""
from model import (cell, document, field, footnote, image, p, picture, row, run, section, sentences, table)
from subjects_text import HEADINGS

SANS = {"font": "Carlito", "size": 11}


def letter():
    return document(section(
        p("Camille Exemple", after=0), p("3 rue des Tilleuls", after=0), p("00000 Villeneuve-Fictive", after=18),
        p("Atelier des Roseaux", left=9.0), p("12 quai Imaginaire", left=9.0), p("00000 Port-Inventé", left=9.0, after=24),
        p("Villeneuve-Fictive, le 14 mars 2025", align="right", after=18),
        p(run("Objet : ", bold=True), "demande de devis pour une bibliothèque", after=12),
        p("Madame, Monsieur,", after=10),
        *[p(sentences(5, 2000 + i), align="justify", first=1.0, after=8) for i in range(4)],
        p("Je vous prie d’agréer, Madame, Monsieur, mes salutations distinguées.", after=36),
        p("Camille Exemple", align="right")), base=SANS)


def resume():
    def job(dates, title, seed):
        return row(cell(p(run(dates, color="1f4e79", bold=True))), cell(p(run(title, bold=True)), p(sentences(2, seed))))

    photo = picture("portrait", 90, 120, seed=9)
    return document(section(
        p(image(photo, 2.7, 3.6, wrap="square", x=14.0, y=0.0), run("Alex Modèle", size=26, bold=True), after=4),
        p(run("Menuiserie et agencement", size=14, color="595959"), after=4),
        p("alex.modele@example.org  •  01 23 45 67 89", after=40),
        p("Expérience", style="Heading1"),
        table([3.5, 13.5], job("2021 – 2025", "Chef d’atelier, Les Roseaux", 2101), job("2017 – 2021", "Ébéniste, Bois & Fils", 2102),
              job("2014 – 2017", "Apprentissage, Compagnie du Chêne", 2103), borders=False),
        p("Formation", style="Heading1"),
        p("2016\tBrevet des métiers d’art", tabs=[(3.5, "left", None)]),
        p("2014\tCertificat de menuiserie", tabs=[(3.5, "left", None)]),
        p("Compétences", style="Heading1"),
        *[p(t, list=("B", 0)) for t in ("Dessin assisté", "Finitions à l’huile", "Conduite d’une équipe de cinq")],
        p("Langues : français, anglais courant.")), base=SANS, styles=HEADINGS, lists={"B": "bullet"})


def report():
    blocks = [p("Rapport annuel de l’atelier", align="center", style="Heading1"), p(sentences(6, 2200), align="justify", after=8)]
    for i in range(5):
        blocks += [p(f"{i + 1}. Activité du trimestre {i + 1}", style="Heading2"),
                   p(sentences(7, 2210 + i), footnote(p(sentences(1, 2260 + i))), align="justify", after=8),
                   p(sentences(5, 2220 + i), align="justify", after=8),
                   *[p(sentences(1, 2230 + i * 4 + j), list=("B", 0)) for j in range(3)]]
    totals = [row(cell("Trimestre", shade="d9e2f3"), cell("Commandes", shade="d9e2f3"), cell("Montant", shade="d9e2f3"), header=True)]
    totals += [row(f"T{i}", str(14 + i * 3), f"{12500 + i * 1340} €") for i in range(1, 5)]
    blocks += [p("Bilan", style="Heading2"), table([6.0, 5.0, 5.0], *totals),
               p(image(picture("chart", 320, 160, seed=11), 12.0, 6.0), align="center", before=12)]
    return document(section(*blocks, headers={"default": [p("Rapport annuel", align="right")]},
                            footers={"default": [p(field("page"), " / ", field("pages", "4"), align="center")]},
                            margins=(2.5, 2.0, 2.5, 2.0)), base=SANS, styles=HEADINGS, lists={"B": "bullet"})


def thesis():
    title = section(p("Université Imaginaire", align="center", after=120),
                    p(run("Mémoire de fin d’études", size=24, bold=True), align="center", after=24),
                    p(run("La mesure des distances entre villages", size=16, italic=True), align="center", after=200),
                    p("Présenté par Sacha Inventé", align="center"))
    blocks = [p("Sommaire", style="Heading1")]
    blocks += [p(f"Chapitre {i}\t{i * 2 + 1}", tabs=[(16.0, "right", "dots")]) for i in range(1, 4)]
    for i in range(1, 4):
        blocks.append(p(f"Chapitre {i}", style="Heading1", page_break_before=True))
        for j in range(1, 4):
            blocks.append(p(f"{i}.{j} Observations", style="Heading2"))
            blocks += [p(sentences(6, 2300 + i * 20 + j * 3), footnote(p(sentences(1, 2400 + i + j))),
                         align="justify", first=1.0, line=1.5, after=6),
                       p(sentences(8, 2330 + i * 20 + j * 3), align="justify", first=1.0, line=1.5, after=6)]
    body = section(*blocks, footers={"default": [p(field("page"), align="center")]}, margins=(2.5, 2.5, 2.5, 3.0))
    return document(title, body, styles=HEADINGS)


def invoice():
    lines = [("Étagère en chêne", 2, 145), ("Bureau sur mesure", 1, 690), ("Pose et réglage", 3, 55), ("Huile de finition", 4, 18),
             ("Transport", 1, 80)]
    head = row(*[cell(p(run(t, bold=True)), shade="d9d9d9") for t in ("Désignation", "Quantité", "Prix unitaire", "Total")])
    rows = [row(name, cell(p(str(q), align="center")), cell(p(f"{u},00 €", align="right")), cell(p(f"{q * u},00 €", align="right")))
            for name, q, u in lines]
    total = sum(q * u for _, q, u in lines)
    foot = row(cell(p(run("Total à payer", bold=True), align="right"), span=3),
               cell(p(run(f"{total},00 €", bold=True), align="right")))
    return document(section(
        p(image(picture("logo", 100, 60, seed=13), 3.0, 1.8), "   ", run("Atelier des Roseaux", size=20, bold=True)),
        p("12 quai Imaginaire, 00000 Port-Inventé", after=24),
        p(run("Facture n° 2025-0042", size=16, bold=True), align="right"), p("Date : 14/03/2025", align="right", after=18),
        p("Client : Camille Exemple", after=18),
        table([7.0, 2.5, 3.5, 3.5], head, *rows, foot),
        p("Règlement à trente jours. Aucun escompte pour paiement anticipé.", before=24, border=(0.5, "808080")),
        footers={"default": [p("Document fictif, sans valeur", align="center")]}), base=SANS)


SUBJECTS = {"letter": [letter], "resume": [resume], "report": [report], "thesis": [thesis], "invoice": [invoice]}
