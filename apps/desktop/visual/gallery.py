"""Create a static, offline index next to the verified PNG files."""
import json
from html import escape
from pathlib import Path
import sys


def gallery(root):
    data = json.loads((root / "manifest.json").read_text())
    report = json.loads((root / "audit.json").read_text())
    pages = []
    for theme in data["themes"]:
        for w, h in data["matrix"]:
            group = f"{theme}/{w}x{h}"
            label = "Oscuro" if theme == "dark" else "Claro"
            pages.append((group, f"{label} · {w} × {h}"))
    for index, (group, title) in enumerate(pages):
        prefix = "../../" if index else ""
        output = root / group / "index.html" if index else root / "index.html"
        nav = []
        for i, (name, label) in enumerate(pages):
            href = prefix + (name + "/" if i else "") + "index.html"
            nav.append(f'<a href="{href}" {"aria-current=page" if index == i else ""}>{label}</a>')
        cards = []
        for r in data["records"]:
            if not r["filename"].startswith(group+"/"):
                continue
            stats = report["results"][r["filename"]]
            warnings = stats["warnings"].copy()
            if r.get("indirect"):
                warnings.append("Se abrió desde el controlador de navegación tras fallar el enlace.")
            if "diff" in stats and stats["diff"]["pixels"]:
                warnings.append(f'Repetición: {stats["diff"]["percent"]} % de píxeles distintos')
            name = escape(r["name"])
            url = prefix + r["filename"]
            box = r["boxes"].get("main", {}).get("rect")
            detail = f" · Área central {box[2]} × {box[3]} px" if box else ""
            cards.append(f'''<article id="{r['id']}"><a href="{url}">
              <img src="{url}" alt="{name}" loading="lazy" width="{r['size'][0]}" height="{r['size'][1]}">
              <h2>{name}</h2></a><p>{escape(r["category"])}{detail}</p>
              <small>{escape(" · ".join(warnings))}</small></article>''')
        output.write_text(f"""<!doctype html><html lang="es"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Ritmiq 1.13.0 · {title}</title><style>
body{{background:#0a0a0c;color:#ececf1;font:16px/1.5 Inter,system-ui;margin:3vw}}
a{{color:inherit;text-decoration:none}}a:hover,a:focus-visible{{color:#c6baff;text-decoration:underline}}
nav{{display:flex;flex-wrap:wrap;gap:8px;margin:1.6rem 0}}nav a{{padding:.5rem .75rem;background:#1c1c24;border-radius:8px}}
[aria-current]{{background:#5437c6}} main{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,420px),1fr));gap:2rem 1.5rem}}
img{{display:block;width:100%;height:auto;border-radius:8px;outline:1px solid #33333b}}
h2{{font-size:1.1rem;margin:.5rem 0 0}}p{{margin:0;color:#b8b8c5}}small{{color:#ffb26d}}
</style><h1>Ritmiq Desktop 1.13.0 · {title}</h1>
<p>{len(cards)} escenas con datos ficticios. Abre una imagen para verla a escala original.</p>
<nav>{''.join(nav)}</nav>
<nav>{''.join(f'<a href="{prefix}{f}.json">{label}</a>' for f,label in
    [('inventory','Inventario'),('manifest','Geometría y controles'),('fixture','Datos de prueba'),('audit','Verificación')])}</nav>
<main>{''.join(cards)}</main></html>""")


def collection(root):
    """Link both real system runs, keeping everything usable from file://."""
    for folder in ("arch", "fedora"):
        gallery(root / folder)
    frames = "".join(f'<a href="resources/{theme}-{ms}.png">{ms} ms</a>'
                     for theme in ("dark", "light") for ms in (0, 600, 1200, 1800, 2400))
    for path in ["cross.json", "accessibility.json", "resources/resources.json"]:
        if not (root / path).is_file():
            raise FileNotFoundError(path)
    systems = []
    for folder, title, size in (("arch", "Arch Linux", "1680x680"), ("fedora", "Fedora", "934x1000")):
        report = json.loads((root / folder / "audit.json").read_text())
        systems.append(f'''<a href="{folder}/dark/{size}/index.html"><img alt="Inicio en {title}"
        src="{folder}/dark/{size}/home.png"><h2>{title} · {report['count']} capturas</h2></a>''')
    (root / "index.html").write_text(f"""<!doctype html><html lang="es"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Ritmiq · Referencia de Desktop 1.13.0</title><style>
body{{background:#0a0a0c;color:#ececf1;font:16px/1.5 Inter,system-ui;margin:4vw auto;padding:0 4vw;max-width:1300px}}
a{{color:#c4b5fd}}a:hover,a:focus-visible{{color:white}}h1{{font-size:clamp(2rem,4vw,3rem);margin-bottom:0}}
main{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,360px),1fr));gap:2rem;margin:2.5rem 0}}
img{{width:100%;height:clamp(220px,26vw,360px);object-fit:cover;object-position:top left;border-radius:12px}}
main a{{text-decoration:none;color:inherit}}nav,section{{display:flex;flex-wrap:wrap;gap:1rem}}
section a:nth-child(1)::before{{content:"Oscuro · "}}section a:nth-child(6)::before{{content:"Claro · "}}
</style><h1>Ritmiq Desktop 1.13.0</h1>
<p>Referencia para GTK4 · 66 escenas por tamaño y tema · datos ficticios</p>
<main>{''.join(systems)}</main>
<h2>Racha y estadísticas mensuales</h2><section>{frames}</section>
<h2>Mediciones</h2><nav><a href="arch/audit.json">Repetición en Arch</a>
<a href="cross.json">Fedora frente a Arch</a><a href="accessibility.json">Árbol de accesibilidad</a>
<a href="resources/resources.json">Animaciones y recursos</a><a href="arch/inventory.json">Inventario</a>
</nav></html>""")


if __name__ == "__main__":
    (collection if "--collection" in sys.argv else gallery)(Path(sys.argv[1]))
