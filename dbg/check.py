import sys
from qgis.core import QgsApplication, QgsProject
app = QgsApplication([], False); app.initQgis()
path = sys.argv[1]
p = QgsProject.instance()
ok = p.read(f"geopackage:{path}?projectName=t")
print("DBG read", ok)
for l in p.mapLayers().values():
    r = l.renderer() if hasattr(l, "renderer") else None
    extra = ""
    if l.type() == 1 and r is not None:
        extra = f" renderer={r.type()} bands={l.bandCount()} dtype={l.dataProvider().dataType(1)}"
        if r.type() == "paletted":
            extra += " classes=" + ",".join(f"{c.value}:{c.label}" for c in r.classes())
        st = l.dataProvider().bandStatistics(1)
        extra += f" min={st.minimumValue} max={st.maximumValue}"
    print("DBG layer", l.name(), "valid", l.isValid(), l.source(), extra)
app.exitQgis()
