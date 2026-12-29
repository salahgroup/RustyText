"""Run with LibreOffice's Python against a headless rt_doc_test pipe."""

from pathlib import Path
import time
import uno
from com.sun.star.connection import NoConnectException
from com.sun.star.beans import PropertyValue


def prop(name, value):
    p = PropertyValue()
    p.Name, p.Value = name, value
    return p


ctx = uno.getComponentContext()
resolver = ctx.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", ctx)
for attempt in range(50):
    try:
        ctx = resolver.resolve("uno:pipe,name=rt_doc_test;urp;StarOffice.ComponentContext")
        break
    except NoConnectException:
        if attempt == 49:
            raise
        time.sleep(0.2)
desktop = ctx.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", ctx)
folder = Path("target/doc-corpus").resolve()
for source in sorted(folder.glob("*.fodt")):
    doc = desktop.loadComponentFromURL(
        source.as_uri(), "_blank", 0, (prop("Hidden", True), prop("FilterName", "OpenDocument Text Flat XML"))
    )
    try:
        lines, styles, lists, tables = [], [], [], []
        for p in doc.Text:
            if p.supportsService("com.sun.star.text.TextTable"):
                names = p.CellNames
                tables.append(str(p.Rows.Count) + "/" + str(len(names)))
                lines.extend(p.getCellByName(name).String for name in names)
            else:
                lines.append(p.String)
                styles.append(p.ParaStyleName)
                if p.NumberingStyleName:
                    lists.append(str(p.NumberingLevel))
                for run in p:
                    if run.CharStyleName:
                        styles.append(run.CharStyleName)
        result = ["\n".join(lines), ",".join(styles), ",".join(lists), ",".join(tables)]
        print(source.stem, repr(result), flush=True)
        source.with_suffix(".source").write_text("\0".join(result), encoding="utf-8")
        if source.stem == "bold":
            doc.storeToURL(
                (folder.parent / "protected.doc").as_uri(),
                (prop("FilterName", "MS Word 97"), prop("Password", "fixture"), prop("Overwrite", True)),
            )
    finally:
        doc.close(True)

desktop.terminate()
