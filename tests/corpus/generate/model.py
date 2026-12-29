"""Format-neutral description of a document, written twice: as ODT and as DOCX."""
import random
import struct
import zipfile
import zlib


class Node:
    """Plain record: keyword arguments become attributes, missing ones read as None."""

    def __init__(self, **kw):
        self.__dict__.update(kw)

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        return None


def run(text, **props):
    return Node(kind="run", text=text, props=props)


def field(name, result="1"):
    return Node(kind="field", name=name, result=result)


def footnote(*paras):
    return Node(kind="note", endnote=False, paras=list(paras))


def endnote(*paras):
    return Node(kind="note", endnote=True, paras=list(paras))


def image(picture, width, height, **anchor):
    """Sizes in cm. Without `wrap` the picture sits in the line."""
    return Node(kind="image", picture=picture, width=width, height=height, **anchor)


def frame(paras, width, height, **anchor):
    return Node(kind="frame", paras=paras, width=width, height=height, **anchor)


PAGE_BREAK = Node(kind="pagebreak")


def p(*content, **props):
    """Paragraph; strings are unformatted runs."""
    return Node(kind="para", content=[run(c) if isinstance(c, str) else c for c in content], **props)


def cell(*blocks, **props):
    return Node(blocks=[p(b) if isinstance(b, str) else b for b in blocks] or [p()], **props)


def row(*cells, **props):
    return Node(cells=[cell(c) if isinstance(c, str) else c for c in cells], **props)


def table(widths, *rows, **props):
    """Column widths in cm."""
    return Node(kind="table", widths=widths, rows=list(rows), **props)


def section(*blocks, **props):
    """Page lengths in cm; `columns` count; `headers`/`footers` map default|first|even to paragraphs."""
    return Node(blocks=list(blocks), **props)


def document(*sections, **props):
    return Node(sections=list(sections), **props)


def simple(*blocks, **props):
    return document(section(*blocks), **props)


def picture(name, width=160, height=100, seed=1):
    """A deterministic PNG made of coloured blocks and a diagonal."""
    rng = random.Random(seed)
    colours = [bytes(rng.randrange(30, 230) for _ in range(3)) for _ in range(20)]
    lines = bytearray()
    for y in range(height):
        lines.append(0)
        for x in range(width):
            band = colours[(x * 5 // width) + 5 * (y * 4 // height)]
            lines += b"\0\0\0" if abs(x * height - y * width) < 2 * width else band

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    head = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(bytes(lines), 9)) + chunk(b"IEND", b"")
    return Node(name=name, data=data)


WORDS = (
    "le vent porte une odeur de pluie sur la colline et chaque maison garde sa lumière allumée tandis que les "
    "enfants comptent les barques revenues au port avant la tombée de la nuit nous avons mesuré la distance entre "
    "deux villages puis noté les résultats dans un grand cahier bleu rangé près de la fenêtre où le chat dort "
    "paisiblement depuis le matin sans remarquer le bruit des outils dans l'atelier voisin"
).split()


def words(count, seed):
    rng = random.Random(seed)
    return " ".join(rng.choice(WORDS) for _ in range(count))


def sentences(count, seed):
    rng = random.Random(seed)
    out = []
    for i in range(count):
        text = words(rng.randrange(7, 17), seed * 1000 + i)
        out.append(text[0].upper() + text[1:] + ".")
    return " ".join(out)


def escape(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")


def write_zip(path, members, stored_first=None):
    """Same bytes on every run: fixed timestamps and order."""
    with zipfile.ZipFile(path, "w") as z:
        for name, data in members:
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_STORED if name == stored_first else zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, data.encode() if isinstance(data, str) else data)
