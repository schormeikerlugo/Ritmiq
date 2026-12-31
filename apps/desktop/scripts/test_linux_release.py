import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('release', Path(__file__).with_name('linux-release.py'))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class PrivateUpdates(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        p = Path(tmp.name)
        self.feed = p / 'feed'
        self.feed.mkdir()
        self.current = p / 'apps/Ritmiq.AppImage'
        mock = patch.multiple(release, LIB=p, APPS=p / 'apps', CURRENT=self.current, KEY=p / 'key.pem',
                              fetch=lambda name, target: shutil.copyfile(self.feed / name, target))
        mock.start()
        self.addCleanup(mock.stop)
        release.init_key()

    def sign(self, tag):
        path = self.feed / f'Ritmiq-{tag}.AppImage'
        path.write_bytes(b'local test package')
        metadata = self.feed / 'release.json'
        metadata.write_text(json.dumps(dict(target='ritmiq-linux-x64', version=tag,
                                            size=path.stat().st_size, sha256=release.digest(path))))
        release.run('openssl', 'pkeyutl', '-sign', '-rawin', '-inkey', release.KEY,
                    '-in', metadata, '-out', self.feed / 'release.sig')
        return path

    def test_only_newer_verified_releases_replace_link(self):
        self.sign('1.13.0')
        release.update()
        old = self.current.resolve()
        self.sign('1.12.0')
        with self.assertRaises(ValueError):
            release.update()
        bad = self.sign('1.14.0')
        bad.write_bytes(b'modified payload')
        with self.assertRaises(ValueError):
            release.update()
        self.assertEqual(self.current.resolve(), old)
        self.sign('1.14.0')
        release.update()
        self.assertTrue(old.exists())
        self.assertEqual(self.current.resolve().name, 'Ritmiq-1.14.0.AppImage')

    def test_reject_modified_manifest(self):
        self.sign('1.13.0')
        (self.feed / 'release.json').write_text('{}')
        with self.assertRaises(subprocess.CalledProcessError):
            release.update()
        self.assertFalse(self.current.exists())


if __name__ == '__main__':
    unittest.main()
