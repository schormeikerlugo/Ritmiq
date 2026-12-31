import json
import hashlib
import unittest
from tempfile import TemporaryDirectory
from pathlib import Path

from PIL import Image

from audit import audit, layout
from gallery import gallery


class AuditTest(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.name = "dark/32x16/login.png"
        self.png = self.root / self.name
        self.png.parent.mkdir(parents=True)
        self.image = Image.new("RGB", (32, 16))
        self.image.putpixel((0, 0), (255, 0, 0))
        self.image.save(self.png)
        record = dict(filename=self.name, size=[32, 16], theme="dark", view="auth", expected="auth",
                      id="login", dpr=1, broken=0, boxes={}, category="Acceso", name="Entrar",
                      sha256=hashlib.sha256(self.png.read_bytes()).hexdigest())
        self.manifest = dict(matrix=[[32, 16]], records=[record], themes=["dark"])
        self.write_manifest()
        (self.root / "inventory.json").write_text('{"routes":{}}')

    def write_manifest(self):
        (self.root / "manifest.json").write_text(json.dumps(self.manifest))

    def test_exact_and_gallery(self):
        report = audit(self.root, self.root)
        self.assertEqual(report["identical"], 1)
        (self.root / "audit.json").write_text(json.dumps(report))
        gallery(self.root)
        self.assertIn(self.name, (self.root / "index.html").read_text())

    def test_one_pixel(self):
        other = self.root / "gtk"
        file = other / self.name
        file.parent.mkdir(parents=True)
        self.image.putpixel((5, 6), (0, 12, 0))
        self.image.save(file)
        result = audit(self.root, other, diff_dir=self.root / "diff")["results"][self.name]["diff"]
        self.assertEqual((result["pixels"], result["over8"], result["bounds"]), (1, 1, (5, 6, 6, 7)))
        self.assertTrue((self.root / "diff" / self.name).is_file())

    def test_invalid_images_and_missing_candidate(self):
        with self.assertRaises(FileNotFoundError):
            audit(self.root, self.root / "empty")
        with self.assertRaisesRegex(ValueError, "comparables"):
            audit(self.root, self.root / "empty", subset=True)
        self.png.write_bytes(b"bad")
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            audit(self.root)

    def test_missing_theme(self):
        self.manifest["themes"].append("light")
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "Matriz"):
            audit(self.root)

    def test_panel_overflow(self):
        item = dict(size=[934, 1000], view="playlist", boxes={
            "main": dict(rect=[256, 72, 106, 832], scroll=[106, 515]),
            "panel": dict(rect=[718, 8, 380, 896], scroll=[380, 380]),
        })
        self.assertEqual(layout(item), ["main: exceso horizontal de 409 px", "panel: fuera de la ventana"])


if __name__ == "__main__":
    unittest.main()
