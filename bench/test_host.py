import importlib.util
import json
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("host", Path(__file__).with_name("host.py"))
host = importlib.util.module_from_spec(spec)
spec.loader.exec_module(host)


class LegacyHostTests(unittest.TestCase):
    def test_cannot_start_replacement_backends(self):
        with (
            patch.object(host.sys, "argv", ["host.py", "up", "--bind", "192.168.1.50"]),
            patch.object(host.subprocess, "run") as run,
        ):
            with self.assertRaisesRegex(RuntimeError, "Keep the APIs in Kubernetes"):
                host.main()
            run.assert_not_called()

    def test_checks_both_ownerships_before_removing_anything(self):
        good = SimpleNamespace(
            returncode=0, stdout=json.dumps([{"Config": {"Labels": {host.LABEL: "1"}}}])
        )
        bad = SimpleNamespace(returncode=0, stdout=json.dumps([{"Config": {"Labels": None}}]))
        with patch.object(host.subprocess, "run", side_effect=[good, bad]) as run:
            with self.assertRaisesRegex(RuntimeError, "unrelated"):
                host.down()
            self.assertTrue(
                all(c.args[0][1:3] == ["container", "inspect"] for c in run.call_args_list)
            )

    def test_removes_only_owned_legacy_names(self):
        owned = SimpleNamespace(
            returncode=0, stdout=json.dumps([{"Config": {"Labels": {host.LABEL: "1"}}}])
        )
        with patch.object(host.subprocess, "run", return_value=owned) as run:
            host.down()
            deletes = [c.args[0] for c in run.call_args_list if c.args[0][1] == "rm"]
            self.assertEqual(deletes, [["docker", "rm", "--force", name] for name in host.NAMES])


if __name__ == "__main__":
    unittest.main()
