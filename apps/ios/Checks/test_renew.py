import contextlib
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import renew


class RenewalTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        patcher = patch.multiple(renew, STATE=Path(self.tmp.name) / "state.json",
                                 ROOT=Path(self.tmp.name), PROFILES=Path(self.tmp.name) / "profiles")
        patcher.start()
        self.addCleanup(patcher.stop)
        self.clock = patch("renew.time.time", return_value=1000000)
        self.clock.start()
        self.addCleanup(self.clock.stop)
        self.due = 1000000 + renew.WINDOW
        self.state = {"profiles": self.profiles(self.due + 200, self.due), "url": "old"}

    def profiles(self, app, jam):
        return {renew.BUNDLE: {"expires": app}, renew.BUNDLE + ".jam": {"expires": jam}}

    def test_not_due_needs_no_phone(self):
        self.state["profiles"] = self.profiles(self.due + 1, self.due + 1)
        with patch("renew.check_device") as check:
            self.assertIn("Vigente", renew.renew(self.state))
            check.assert_not_called()

    def test_no_install_if_only_app_renewed(self):
        with patch("renew.check_device"), patch("renew.device") as device, \
                patch("renew.build", return_value=self.profiles(self.due + 6000, self.due)):
            with self.assertRaises(renew.Pending):
                renew.renew(self.state)
            device.assert_not_called()
            self.assertFalse(renew.STATE.exists())

    def test_test_mode_never_installs_or_changes_registration(self):
        with patch("renew.check_device", return_value="localNetwork"), \
                patch("renew.device") as device, patch("renew.build", return_value=self.state["profiles"]):
            self.assertIn("sin instalar", renew.renew(self.state, test=True))
            device.assert_not_called()
            self.assertFalse(renew.STATE.exists())

    def test_build_uses_registered_device_for_provisioning(self):
        self.state.update(udid="paired-phone", team="team", fingerprint="same")
        with patch("renew.fingerprint", return_value="same"), \
                patch("renew.unlocked", return_value=contextlib.nullcontext("keychain")), \
                patch("renew.run") as run, patch("renew.inspect", return_value=self.state["profiles"]):
            renew.build(self.state)
        args = run.call_args.args
        self.assertEqual(args[args.index("-destination") + 1], "platform=iOS,id=paired-phone")
        self.assertIn("-allowProvisioningUpdates", args)
        self.assertIn("-allowProvisioningDeviceRegistration", args)
        self.assertEqual(args[-2:], ("clean", "build"))

    def test_refresh_uses_current_build_without_changing_installation_record(self):
        cached = self.profiles(self.due + 500, self.due)
        previous = self.state["profiles"]
        with patch("renew.check_device"), patch("renew.build", side_effect=[cached, cached]) as build:
            with self.assertRaises(renew.Pending):
                renew.renew(self.state)
        self.assertEqual(build.call_args.args[0]["profiles"], cached)
        self.assertTrue(build.call_args.kwargs["refresh"])
        self.assertEqual(self.state["profiles"], previous)

    def test_unreachable_phone_keeps_old_registration(self):
        renew.STATE.write_bytes(b"registered")
        with patch("renew.check_device", side_effect=renew.Pending("no connection")), \
                patch("renew.build") as build:
            with self.assertRaises(renew.Pending):
                renew.renew(self.state)
            build.assert_not_called()
        self.assertEqual(renew.STATE.read_bytes(), b"registered")

    def test_changed_installation_or_active_music_blocks_update(self):
        self.state["udid"] = "test"
        responses = [{"hardwareProperties": {"udid": "test"}, "connectionProperties": {
            "transportType": "localNetwork", "pairingState": "paired"}},
            {"passcodeRequired": False}, {"runningProcesses": [{"executable": "/a/Ritmiq.app/Ritmiq"}]}]
        with patch("renew.installed", return_value="old"), patch("renew.device", side_effect=responses):
            with self.assertRaisesRegex(renew.Pending, "Cierra Ritmiq"):
                renew.check_device(self.state, idle=True)
        with patch("renew.installed", return_value="changed"), patch("renew.device", side_effect=responses):
            with self.assertRaisesRegex(renew.Pending, "Cambió"):
                renew.check_device(self.state, idle=True)

    def test_failed_build_restores_profile_without_touching_other_apps(self):
        renew.PROFILES.mkdir()
        original = renew.PROFILES / "12345678-0000-0000-0000-123456789012.mobileprovision"
        other = renew.PROFILES / "other.mobileprovision"
        original.write_bytes(b"old")
        other.write_bytes(b"other")
        recorded = {"uuid": original.stem, "expires": self.due}
        self.state.update(profiles={renew.BUNDLE: recorded}, fingerprint="same")
        with patch("renew.fingerprint", return_value="same"), patch("renew.profile", return_value=recorded), \
                patch("renew.unlocked", side_effect=renew.Pending("blocked")):
            with self.assertRaisesRegex(renew.Pending, "blocked"):
                renew.build(self.state, refresh=True)
        self.assertEqual(original.read_bytes(), b"old")
        self.assertEqual(other.read_bytes(), b"other")

    def test_record_only_after_confirmed_install(self):
        fresh = self.profiles(self.due + 3000, self.due + 3001)
        with patch("renew.check_device", return_value="localNetwork"), \
                patch("renew.installed", side_effect=["old", "new"]), \
                patch("renew.device") as device, patch("renew.build", return_value=fresh):
            with self.assertRaises(renew.Pending):
                renew.renew(self.state)
            self.assertFalse(renew.STATE.exists())
            renew.renew(self.state)
            self.assertEqual(device.call_count, 2)
            self.assertEqual(json.loads(renew.STATE.read_bytes())["url"], "new")


if __name__ == "__main__":
    unittest.main()
