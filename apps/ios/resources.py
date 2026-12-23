"""Build public client settings and three original offline test tracks."""
import json
import math
import os
from pathlib import Path
import struct
import wave

root = Path(__file__).resolve().parent
resources = root / "Generated/Resources"
resources.mkdir(parents=True, exist_ok=True)
assets = root / "Generated/Assets.xcassets"
icons = assets / "AppIcon.appiconset"
icons.mkdir(parents=True, exist_ok=True)
info = {"version": 1, "author": "xcode"}
logo = assets / "RitmiqLogo.imageset"
logo.mkdir(exist_ok=True)
(logo / "logo.png").write_bytes((root.parent.parent / "packages/ui/src/assets/logotipo.png").read_bytes())
(logo / "Contents.json").write_text(json.dumps({
    "info": info, "images": [{"filename": "logo.png", "idiom": "universal", "scale": "1x"}],
    "properties": {"template-rendering-intent": "original"}
}))
(assets / "Contents.json").write_text(json.dumps({"info": info}))
(icons / "Contents.json").write_text(json.dumps({"info": info, "images": [
    {"filename": "Icon.png", "platform": "ios", "idiom": "universal", "size": "1024x1024"}
]}))

spotify = assets / "SpotifyLogo.imageset"
spotify.mkdir(exist_ok=True)
(spotify / "spotify.svg").write_bytes((root / "Spotify.svg").read_bytes())
(spotify / "Contents.json").write_text(json.dumps({
    "info": info, "images": [{"filename": "spotify.svg", "idiom": "universal"}],
    "properties": {"preserves-vector-representation": True, "template-rendering-intent": "original"}
}))

lucide = json.loads((root / "lucide.json").read_text())
(resources / "Lucide-LICENSE.txt").write_text(lucide["license"])
for name, svg in lucide["svg"].items():
    folder = assets / f"rq{name}.imageset"
    folder.mkdir(exist_ok=True)
    (folder / "icon.svg").write_text(svg)
    (folder / "Contents.json").write_text(json.dumps({
        "info": info, "images": [{"filename": "icon.svg", "idiom": "universal"}],
        "properties": {"preserves-vector-representation": True, "template-rendering-intent": "template"}
    }))

settings = {}
for path in [root.parent.parent / ".env.production", root / ".env"]:
    if path.exists():
        for line in path.read_text().splitlines():
            key, _, value = line.partition("=")
            settings[key.strip()] = value.strip().strip("\"'")
keys = ["VITE_SUPABASE_URL", "VITE_SUPABASE_ANON_KEY", "VITE_SERVER_URL"]
public = {key: os.getenv(key, settings.get(key, "")) for key in keys}
key = public["VITE_SUPABASE_ANON_KEY"]
if key and not key.startswith("sb_publishable_"):
    import base64
    if json.loads(base64.urlsafe_b64decode(key.split(".")[1] + "===")).get("role") != "anon":
        raise ValueError("Se requiere la clave pública de Supabase")
(resources / "Client.json").write_text(json.dumps(public))

rate = 22050
for track, root_hz in enumerate([220, 261.63, 196]):
    with wave.open(str(resources / f"demo{track}.wav"), "wb") as file:
        file.setparams((1, 2, rate, 0, "NONE", "NONE"))
        for step in [0, 7, 12, 14, 15, 14, 7, 3] * 4:
            freq = 2 * math.pi * root_hz * 2 ** (step / 12)
            samples = (i / rate for i in range(rate // 2))
            file.writeframes(b"".join(struct.pack("<h", int(6300 * math.sin(freq * t)
                * min(1, t * 80) * (1 - 2 * t) ** 2)) for t in samples))
