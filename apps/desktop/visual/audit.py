"""Verify Electron references and compare matching screenshots, including GTK PNGs."""
import argparse
import hashlib
import json
import re
from pathlib import Path

import numpy as np
from PIL import Image, ImageChops


def check(condition, message):
    if not condition:
        raise ValueError(message)


def load(root):
    manifest = json.loads((root / "manifest.json").read_text())
    inventory = json.loads((root / "inventory.json").read_text())
    records = manifest["records"]
    scenes = {r["id"] for r in records}
    expected = {f"{t}/{w}x{h}/{s}.png" for t in manifest["themes"]
                for w, h in manifest["matrix"] for s in scenes}
    check(len(expected) == len(records) and expected == {r["filename"] for r in records},
          "Matriz incompleta o duplicada")
    check({r["view"] for r in records} == set(inventory["routes"]) | {"auth"}, "Faltan rutas")
    for r in records:
        name = r["filename"]
        w, h = r["size"]
        check(re.fullmatch(r"(light|dark)/\d+x\d+/[a-z-]+\.png", name)
              and name == f"{r['theme']}/{w}x{h}/{r['id']}.png", f"Ruta inesperada: {name}")
        file = root / name
        check(hashlib.sha256(file.read_bytes()).hexdigest() == r["sha256"], f"SHA-256: {name}")
        with Image.open(file) as im:
            check(im.format == "PNG" and im.size == (w, h), f"Tamaño: {name}")
            im.load()
            check(any(hi-lo > 24 for lo, hi in im.getextrema()[:3]), f"Captura vacía: {name}")
        check(r["dpr"] == 1 and not r["broken"], f"Escala o imágenes rotas: {name}")
        check(r["view"] == r["expected"], f"Vista: {name}")
        if r["view"] != "auth":
            boxes = r["boxes"]
            check(boxes["sidebar"]["rect"][2] == 240, f"Barra lateral: {name}")
            check(boxes["player"]["rect"][3] == (60 if h <= 720 else 88), f"Reproductor: {name}")
        if r["id"] in {"home", "auto"}:
            check({"month", "streak"} <= r["boxes"].keys(), f"Faltan indicadores: {name}")
    return manifest


def layout(r):
    """Report measurable risks; truncation inside individual labels needs visual review."""
    warnings = []
    w, h = r["size"]
    boxes = r["boxes"]
    for key in ("main", "bar", "player", "queue", "panel", "dialog", "menu"):
        # NowPlaying's first dialog child is scrollable content inside "panel".
        if key == "dialog" and r.get("dialog") == "Reproductor":
            continue
        if key not in boxes:
            if key == "main" and r["view"] != "auth":
                warnings.append("Área central sin ancho visible")
            continue
        b = boxes[key]
        x, y, width, height = b["rect"]
        if x < -1 or x+width > w+1 or y < -1 or y+height > h+1:
            warnings.append(f"{key}: fuera de la ventana")
        excess = b["scroll"][1]-b["scroll"][0]
        if excess > 1:
            warnings.append(f"{key}: exceso horizontal de {excess} px")
    return warnings


def compare(reference, candidate, name, diff_dir=None):
    if (reference / name).read_bytes() == (candidate / name).read_bytes():
        return {"pixels": 0, "percent": 0, "mae": 0, "over8": 0}
    with Image.open(reference / name) as a, Image.open(candidate / name) as b:
        check(a.size == b.size and b.format == "PNG", f"Dimensiones o formato: {name}")
        diff = ImageChops.difference(a.convert("RGB"), b.convert("RGB"))
        bounds = diff.getbbox()
        if not bounds:
            return {"pixels": 0, "percent": 0, "mae": 0, "over8": 0}
        delta = np.asarray(diff)
        max_channel = delta.max(axis=2)
        count = int(np.count_nonzero(max_channel))
        if diff_dir:
            target = diff_dir / name
            target.parent.mkdir(parents=True, exist_ok=True)
            diff.point(lambda x: min(255, x*4)).save(target)
        return {"pixels": count, "percent": round(100*count/max_channel.size, 6),
                "mae": round(float(delta.mean()), 6),
                "over8": int(np.count_nonzero(max_channel > 8)), "bounds": bounds}


def audit(root, candidate=None, subset=False, diff_dir=None):
    manifest = load(root)
    records = manifest["records"]
    indexed = {}
    if candidate and (candidate / "manifest.json").exists():
        other = json.loads((candidate / "manifest.json").read_text())
        indexed = {r["filename"]: r for r in other["records"]}
    results = {}
    for r in records:
        name = r["filename"]
        item = {"warnings": layout(r)}
        if candidate and (not subset or (candidate / name).is_file()):
            item["diff"] = compare(root, candidate, name, diff_dir)
            if name in indexed:
                a, b = r["boxes"], indexed[name]["boxes"]
                item["shifted"] = sorted(k for k in a.keys() | b.keys()
                                         if a.get(k, {}).get("rect") != b.get(k, {}).get("rect"))
                item["scrolled"] = sorted(k for k in a.keys() & b.keys()
                                          if a[k].get("offset") != b[k].get("offset"))
                if "controls" in indexed[name] and "controls" in r:
                    item["controlsChanged"] = ([c["rect"] for c in r["controls"]] !=
                                               [c["rect"] for c in indexed[name]["controls"]])
        results[name] = item
    comparisons = [i["diff"] for i in results.values() if "diff" in i]
    check(not candidate or comparisons, "No hay imágenes comparables")
    return {"count": len(records), "scenes": len({r["id"] for r in records}),
            "warnings": sum(bool(i["warnings"]) for i in results.values()),
            "compared": len(comparisons), "identical": sum(not d["pixels"] for d in comparisons),
            "results": results}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("--against", type=Path)
    parser.add_argument("--subset", action="store_true", help="Comparar solo PNG disponibles")
    parser.add_argument("--diff-dir", type=Path, help="Guardar diferencias RGB amplificadas ×4")
    parser.add_argument("--strict", action="store_true", help="Fallar ante cualquier píxel distinto")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.diff_dir:
        args.diff_dir.mkdir(parents=True, exist_ok=False)
    report = audit(args.reference, args.against, args.subset, args.diff_dir)
    path = args.output or args.reference / "audit.json"
    with path.open("w" if not args.output else "x") as f:
        json.dump(report, f, ensure_ascii=False, indent=2)
    print({k: v for k, v in report.items() if k != "results"})
    if args.strict and report["compared"] != report["identical"]:
        raise SystemExit(1)
