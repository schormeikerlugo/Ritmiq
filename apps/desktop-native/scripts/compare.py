"""Compare only the native activity cards with their Electron 1.13.0 crops."""
from argparse import ArgumentParser
import json
from pathlib import Path
import sys
import tempfile

from PIL import Image, ImageChops

VISUAL = Path(__file__).resolve().parents[2] / "desktop/visual"
sys.path.insert(0, str(VISUAL))
from audit import compare, check


def samples(reference):
    if not reference:
        # A fresh checkout contains one reference at the PC's window size.
        yield "dark-1680.png", VISUAL / "samples/arch-home.png", (280, 322, 1632, 417)
        return
    data = json.loads((reference / "manifest.json").read_text())
    for r in data["records"]:
        if r["id"] != "home":
            continue
        boxes = [c["rect"] for c in r["controls"]
                 if c["name"].startswith("Racha:") or "horas escuchadas" in c["name"]]
        check(len(boxes) == 2, f"Indicadores ausentes: {r['filename']}")
        left, right = sorted(boxes)
        x, y, _, h = left
        area = tuple(map(round, (x, y, right[0]+right[2], y+h)))
        yield f"{r['theme']}-{r['size'][0]}.png", reference / r["filename"], area


def check_gallery(folder):
    def diff(a, b):
        with Image.open(folder / f"{a}.png") as before, Image.open(folder / f"{b}.png") as after:
            return ImageChops.difference(before.convert("RGB"), after.convert("RGB")).getbbox()

    check(diff("components-light", "components-dark"), "El tema no cambió")
    check(not diff("components-dark", "reduced"), "Movimiento detectado en modo reducido")
    check(diff("components-light", "empty"), "El filtro de canciones no cambió")
    check(diff("icons", "filtered"), "El filtro de iconos no cambió")
    check(diff("motion-start", "motion-next"), "Los indicadores no se animaron")


def run(folder, reference, other):
    check_gallery(folder)
    results = {}
    if other:
        check_gallery(other)
        static = ["components-dark", "components-light", "empty", "filtered", "icons", "tokens", "reduced"]
        static += [f"{theme}-{w}" for theme in ("dark","light") for w in (2560,1920,1680,934,940)]
        equal = sum(compare(folder, other, f"{name}.png")["pixels"] == 0 for name in static)
        print(f"Capturas estáticas idénticas entre equipos: {equal}/{len(static)}")
    with tempfile.TemporaryDirectory() as tmp:
        for name, file, area in samples(reference):
            with Image.open(file) as original:
                original.crop(area).save(Path(tmp) / name)
            delta = compare(Path(tmp), folder, name, folder / "diff")
            count = (area[2]-area[0]) * (area[3]-area[1])
            delta["over8_percent"] = round(delta["over8"] * 100 / count, 3)
            results[name] = {"electron": delta}
            if other:
                results[name]["other_gtk"] = compare(folder, other, name)
            print(f"{name}: error medio RGB {delta['mae']:.3f}/255, "
                  f"{delta['over8_percent']:.3f} % con diferencia >8")
    check(results, "Faltan capturas")
    (folder / "comparison.json").write_text(json.dumps(results, indent=2))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--reference", type=Path, help="Carpeta Arch o Fedora con manifest.json")
    parser.add_argument("--other-gtk", type=Path, help="Segunda serie nativa")
    args = parser.parse_args()
    run(args.folder, args.reference, args.other_gtk)
