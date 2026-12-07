import argparse
import copy
import importlib.util
import io
import json
import tempfile
import unittest
from contextlib import ExitStack, redirect_stdout
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("kube_lan", Path(__file__).with_name("kube_lan.py"))
lan = importlib.util.module_from_spec(spec)
spec.loader.exec_module(lan)


def ok(stdout="", code=0):
    return SimpleNamespace(
        stdout=stdout, stderr="simulated failure" if code else "", returncode=code
    )


class Rig:
    def __init__(self):
        self.services = {}
        self.commands = []
        self.installed = set()
        self.fail_rule = None
        self.add_count = 0
        self.cpus = {app: "1" for app in lan.APPS}

    def resource(self, kind, name, optional=False):
        if kind == "job":
            return None
        if kind == "deployment":
            app = name.removeprefix("sat-tel-")
            return {
                "spec": {
                    "template": {
                        "spec": {
                            "containers": [
                                {"name": app, "resources": {"limits": {"cpu": self.cpus[app]}}}
                            ]
                        }
                    }
                }
            }
        if kind == "service":
            return copy.deepcopy(self.services.get(name))
        raise AssertionError((kind, name))

    def kube(self, *args, **kwargs):
        self.commands.append((args, kwargs))
        if args[0] == "patch":
            self.cpus[args[2].removeprefix("sat-tel-")] = json.loads(args[-1])["spec"]["template"][
                "spec"
            ]["containers"][0]["resources"]["limits"]["cpu"]
        elif args[0] == "create":
            service = json.loads(kwargs["payload"])
            name = service["metadata"]["name"]
            port = 30080 if name.endswith("rust") else 30081
            service["metadata"]["uid"] = f"00000000-0000-0000-0000-{port:012d}"
            service["spec"]["ports"][0]["nodePort"] = port
            self.services[name] = service
            return ok(json.dumps(service))
        elif args[0] == "delete":
            del self.services[args[2]]
        return ok()

    def command(self, args, **kwargs):
        self.commands.append((tuple(args), kwargs))
        if args[:3] == ["docker", "context", "inspect"]:
            return ok(
                json.dumps([{"Endpoints": {"docker": {"Host": "unix:///var/run/docker.sock"}}}])
            )
        if args[:2] == ["docker", "inspect"]:
            return ok(
                json.dumps(
                    [
                        {
                            "Config": {"Labels": {"name.minikube.sigs.k8s.io": lan.PROFILE}},
                            "State": {"Running": True},
                            "NetworkSettings": {
                                "Networks": {"minikube": {"IPAddress": "192.168.49.2"}}
                            },
                            "HostConfig": {"NanoCpus": 6000000000},
                        }
                    ]
                )
            )
        raise AssertionError(args)

    def iptables(self, operation, rule):
        key = (rule[0], rule[1], tuple(rule[2]))
        if operation == "-C":
            return ok(code=0 if key in self.installed else 1)
        if operation == "-I":
            self.add_count += 1
            if self.fail_rule == self.add_count:
                return ok(code=2)
            self.installed.add(key)
        if operation == "-D":
            self.installed.remove(key)
        return ok()

    def patch(self, directory):
        stack = ExitStack()
        for name, value in (
            ("ROOT", Path(directory)),
            ("resource", self.resource),
            ("kube", self.kube),
            ("command", self.command),
            ("iptables", self.iptables),
        ):
            stack.enter_context(patch.object(lan, name, value))
        stack.enter_context(patch.object(lan, "mk", return_value=ok("192.168.49.2\n")))
        stack.enter_context(patch.object(lan, "root_ready"))
        stack.enter_context(patch.object(lan, "health"))
        stack.enter_context(patch.object(lan.socket, "socket"))
        stack.enter_context(
            patch.dict(lan.os.environ, {"DOCKER_HOST": "unix:///var/run/docker.sock"})
        )
        stack.enter_context(redirect_stdout(io.StringIO()))
        return stack


class KubeLanTests(unittest.TestCase):
    def args(self):
        return argparse.Namespace(bind="192.168.1.50", client="192.168.1.60", cpus=4)

    def test_setup_exposes_existing_pods_and_repeat_is_idempotent(self):
        rig = Rig()
        with tempfile.TemporaryDirectory() as tmp, rig.patch(tmp):
            lan.up(self.args())
            self.assertEqual(rig.cpus, {"rust": "4", "python": "4"})
            self.assertEqual(len(rig.installed), 8)
            for app in lan.APPS:
                service = rig.services[f"sat-tel-lan-{app}"]
                self.assertEqual(service["spec"]["selector"], {"app": f"sat-tel-{app}"})
            lan.up(self.args())
            self.assertEqual(rig.add_count, 8)
            self.assertTrue(lan.state_path().exists())
        commands = [c for c, _ in rig.commands]
        self.assertFalse(any("stop" in c or "run" in c or "restart" in c for c in commands))
        created = [json.loads(k["payload"]) for c, k in rig.commands if c[0] == "create"]
        self.assertEqual([r["kind"] for r in created], ["Service", "Service"])

    def test_each_rule_is_scoped_to_tester_and_dedicated_ports(self):
        rig = Rig()
        with tempfile.TemporaryDirectory() as tmp, rig.patch(tmp):
            lan.up(self.args())
            state = lan.read_state()
            for table, chain, rule in lan.rules(state):
                self.assertIn(state["client"], rule)
                self.assertIn("--comment", rule)
                self.assertTrue(any(p in rule for p in ["18080", "18081", "30080", "30081"]))
                self.assertNotIn("0.0.0.0/0", rule)
                if chain == "PREROUTING":
                    self.assertEqual(rule[rule.index("-d") + 1], state["bind"])
                if chain == "POSTROUTING":
                    self.assertIn("MASQUERADE", rule)
                if table == "filter":
                    self.assertIn("--ctorigdstport", rule)
            state["services"] = dict(reversed(list(state["services"].items())))
            self.assertEqual(
                {r[2][-1] for r in lan.rules(state) if r[1] == "PREROUTING"},
                {"192.168.49.2:30080", "192.168.49.2:30081"},
            )

    def test_rule_failure_rolls_back_only_new_access_resources(self):
        rig = Rig()
        rig.fail_rule = 3
        with tempfile.TemporaryDirectory() as tmp, rig.patch(tmp):
            with self.assertRaisesRegex(RuntimeError, "simulated"):
                lan.up(self.args())
            self.assertFalse(rig.installed)
            self.assertFalse(rig.services)
            self.assertFalse(lan.state_path().exists())

    def test_failed_firewall_rollback_preserves_nodeport_reservations(self):
        rig = Rig()
        rig.fail_rule = 3
        with (
            tempfile.TemporaryDirectory() as tmp,
            rig.patch(tmp),
            patch.object(lan, "remove_rules", side_effect=RuntimeError("permissions")),
            patch.object(lan.sys, "stderr", io.StringIO()),
        ):
            with self.assertRaisesRegex(RuntimeError, "simulated"):
                lan.up(self.args())
            self.assertEqual(len(rig.services), 2)
            self.assertTrue(lan.state_path().exists())
            self.assertEqual(len(rig.installed), 2)

    def test_down_preserves_backend_deployments_and_cpu_settings(self):
        rig = Rig()
        with tempfile.TemporaryDirectory() as tmp, rig.patch(tmp):
            lan.up(self.args())
            before = len(rig.commands)
            lan.down(None)
            self.assertFalse(rig.installed)
            self.assertFalse(rig.services)
            self.assertEqual(rig.cpus, {"rust": "4", "python": "4"})
            deletes = [c for c, _ in rig.commands[before:] if c[0] == "delete"]
            self.assertEqual(
                deletes,
                [
                    ("delete", "service", "sat-tel-lan-rust"),
                    ("delete", "service", "sat-tel-lan-python"),
                ],
            )

    def test_existing_service_is_not_adopted(self):
        service = lan.service_manifest("rust")
        service["metadata"]["labels"] = {}
        with self.assertRaisesRegex(RuntimeError, "unrelated"):
            lan.check_service("rust", service)

    def test_invalid_addresses_rejected_before_mutations(self):
        rig = Rig()
        with tempfile.TemporaryDirectory() as tmp, rig.patch(tmp):
            args = self.args()
            args.client = "0.0.0.0"
            with self.assertRaises(ValueError):
                lan.up(args)
            self.assertFalse(rig.commands)

    def test_changed_service_identity_is_preserved_on_down(self):
        rig = Rig()
        with tempfile.TemporaryDirectory() as tmp, rig.patch(tmp):
            lan.up(self.args())
            rig.services["sat-tel-lan-rust"]["metadata"]["uid"] = (
                "11111111-1111-1111-1111-111111111111"
            )
            with self.assertRaisesRegex(RuntimeError, "identity changed"):
                lan.down(None)
            self.assertIn("sat-tel-lan-rust", rig.services)
            self.assertFalse(rig.installed)
            self.assertTrue(lan.state_path().exists())

    def test_cgroup_v1_and_v2_report_same_units(self):
        a = lan.parse_cpu(
            "usage_usec 3500000\nuser_usec 3000000\nsystem_usec 500000\nnr_periods 100\nnr_throttled 20\nthrottled_usec 250000\n"
        )
        b = lan.parse_cpu(
            "usage_nsec 3500000000\nnr_periods 100\nnr_throttled 20\nthrottled_time 250000000\n"
        )
        self.assertEqual(a, b)
        self.assertEqual(a["cpu_seconds"], 3.5)
        self.assertEqual(a["throttled_seconds"], 0.25)


if __name__ == "__main__":
    unittest.main()
