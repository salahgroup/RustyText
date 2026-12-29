# Loads and stores documents in an already running LibreOffice, one request per line.
import sys, time, uno
from com.sun.star.beans import PropertyValue

def prop(name, value):
    return PropertyValue(Name=name, Value=value)

context = uno.getComponentContext()
resolver = context.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", context)
for attempt in range(600):
    try:
        remote = resolver.resolve("uno:pipe,name=%s;urp;StarOffice.ComponentContext" % sys.argv[1])
        break
    except Exception:
        time.sleep(0.1)
desktop = remote.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", remote)
kept = []
print("ready", flush=True)
for line in sys.stdin:
    if line == "quit\n":
        try:
            desktop.terminate()
        except Exception:
            pass  # the bridge closes with the office
        break
    verb, source, infilter, target, outfilter = line.rstrip("\n").split("\t")
    try:
        options = [prop("Hidden", True)] + ([prop("FilterName", infilter)] if infilter else [])
        document = desktop.loadComponentFromURL(uno.systemPathToFileUrl(source), "_blank", 0, tuple(options))
        if verb == "open":
            kept.append(document)
        else:
            store = [prop("FilterName", outfilter), prop("Overwrite", True)]
            if outfilter == "Text (encoded)":
                store.append(prop("FilterOptions", "UTF8"))
            document.storeToURL(uno.systemPathToFileUrl(target), tuple(store))
            document.close(True)
        print("ok", flush=True)
    except Exception as error:
        print("error %r" % error, flush=True)
