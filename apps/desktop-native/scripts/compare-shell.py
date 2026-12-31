"""Verify shell geometry and report pixel differences without conflating preview pages with Electron."""
from argparse import ArgumentParser
import json
from pathlib import Path
import sys

from PIL import Image

VISUAL = Path(__file__).resolve().parents[2] / "desktop/visual"
sys.path.insert(0, str(VISUAL))
from audit import compare, check


def records(folder):
    rows = json.loads((folder / "manifest.json").read_text())["records"]
    result = {r["filename"]: r["boxes"] for r in rows}
    check(len(result) == len(rows) and rows, "Manifiesto vacío o duplicado")
    return result


def run(folder, reference, other):
    native = records(folder)
    electron = records(reference)
    home = {name for name in electron if name.endswith("/home.png")}
    check(home <= native.keys(), "Faltan capturas de Inicio")
    if other:
        check(native == records(other), "La geometría nativa varía entre equipos")
    results = {}
    for name, boxes in native.items():
        w, h = map(int, name.split("/")[1].split("x"))
        with Image.open(folder / name) as image:
            check(image.size == (w, h), f"Tamaño incorrecto: {name}")
        report = {}
        if other:
            report["gtk"] = compare(folder, other, name)
        if name in home:
            for key in ["sidebar", "bar", "search", "main", "player"]:
                check(boxes[key]["rect"] == electron[name][key]["rect"], f"{name}: {key}")
            delta = compare(reference, folder, name, folder / "diff")
            delta["over8_percent"] = round(delta["over8"] * 100 / (w*h), 3)
            report["electron"] = delta
            print(f"{name}: MAE {delta['mae']:.3f}/255, {delta['over8_percent']} % con diferencia >8")
        results[name] = report
    print(f"Geometría de Inicio: {len(home)} casos con 5 zonas coincidentes")
    if other:
        equal = sum(not r["gtk"]["pixels"] for r in results.values())
        print(f"GTK idéntico entre equipos: {equal}/{len(results)}")
    (folder / "comparison.json").write_text(json.dumps(results, indent=2))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--reference", type=Path, default=VISUAL / "reference-1.13.0/arch")
    parser.add_argument("--other-gtk", type=Path)
    args = parser.parse_args()
    run(args.folder, args.reference, args.other_gtk)
