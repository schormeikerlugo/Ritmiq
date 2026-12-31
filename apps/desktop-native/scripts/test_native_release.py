"""Use only ephemeral credentials, fake binaries and a temporary XDG profile."""
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import native_release as release


class ReleaseTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.lib = self.root / "lib"
        self.data = self.root / "data"
        scope = patch.multiple(release, HOME=self.root, LIB=self.lib, DATA=self.data)
        scope.start()
        self.addCleanup(scope.stop)
        self.key = self.root / "test.pem"
        release.run("openssl", "genpkey", "-algorithm", "Ed25519", "-out", self.key)
        self.key.chmod(0o600)
        binary = self.root / "test"
        binary.write_text('#!/bin/sh\nexit 0\n')
        icon = self.root / "test.png"
        icon.write_bytes(b"test")
        self.first = self.root / "first"
        self.second = self.root / "second"
        release.package(self.first, self.key, binary, icon, "2.0.0-beta.1")
        release.package(self.second, self.key, binary, icon, "2.0.0-beta.2")
        self.public = self.first / "public.pem"

    def test_install_backup_upgrade_rollback(self):
        db = self.data / "ritmiq-native/library.sqlite3"
        db.parent.mkdir(parents=True)
        with sqlite3.connect(db) as con:
            con.execute("CREATE TABLE sample AS SELECT 42 AS value")
        con.close()
        release.install(self.first, self.public, False)
        self.assertTrue((self.data / "applications/org.ritmiq.Native.desktop").is_file())
        release.update(self.second)
        self.assertEqual(release.current("current"), "2.0.0-beta.2")
        with sqlite3.connect(self.lib / "before-update.sqlite3") as con:
            self.assertEqual(con.execute("SELECT value FROM sample").fetchone(), (42,))
        con.close()
        with self.assertRaises(ValueError):
            release.update(self.first)
        release.rollback()
        self.assertEqual(release.current("current"), "2.0.0-beta.1")
        self.assertTrue(db.exists())

    def test_reject_modified_package_and_signature(self):
        release.install(self.first, self.public, False)
        (self.second / "ritmiq-native").write_bytes(b"corrupted")
        with self.assertRaises(ValueError):
            release.update(self.second)
        (self.second / "release.sig").write_bytes(b"invalid")
        with self.assertRaises(subprocess.CalledProcessError):
            release.update(self.second)
        self.assertEqual(release.current("current"), "2.0.0-beta.1")


if __name__ == "__main__":
    unittest.main()
