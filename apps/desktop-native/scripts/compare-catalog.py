"""Compare the phase 4 GTK runs and the matching 1.13.0 visual references."""
from argparse import ArgumentParser
import json
from pathlib import Path
import sys

from PIL import Image

VISUAL = Path(__file__).resolve().parents[2] / "desktop/visual"
sys.path.insert(0, str(VISUAL))
from audit import check, compare


def run(folder, reference, other):
    results = {}
    sizes = ["934x1000", "940x560", "1680x680", "1920x1080", "2560x1440"]
    scenes = {
        "dark": ["library", "artists", "artist", "album", "saved", "playlist", "selection"],
        "light": ["library", "album"],
    }
    if reference:
        manifest = json.loads((reference / "manifest.json").read_text())
        refs = {r["filename"] for r in manifest["records"]}
    else:
        refs = set()
    for size in sizes:
        for theme, names in scenes.items():
            extra = ["selection-narrow"] if theme == "dark" and size == "934x1000" else []
            for scene in names + extra:
                file = f"{theme}/{size}/{scene}.png"
                with Image.open(folder / file) as png:
                    check(png.size == tuple(map(int, size.split("x"))), f"Tamaño incorrecto: {file}")
                    png.verify()
                record = {}
                if file in refs:
                    record["electron"] = compare(reference, folder, file, folder / "diff")
                if other:
                    record["gtk"] = compare(folder, other, file)
                results[file] = record
    print(f"PNG verificados: {len(results)}")
    if reference:
        check(any("electron" in r for r in results.values()), "Referencia incompatible")
        for scene in scenes["dark"]:
            stats = [r["electron"]["mae"] for file, r in results.items()
                     if "electron" in r and file.endswith(f"/{scene}.png")]
            if stats:
                print(f"{scene}: {len(stats)} comparaciones, MAE {min(stats):.3f}–{max(stats):.3f}/255")
    if other:
        equal = sum(r["gtk"]["pixels"] == 0 for r in results.values())
        print(f"Coinciden píxel por píxel entre equipos: {equal}/{len(results)}")
    (folder / "comparison.json").write_text(json.dumps(results, indent=2))


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--other-gtk", type=Path)
    args = parser.parse_args()
    run(args.folder, args.reference, args.other_gtk)
