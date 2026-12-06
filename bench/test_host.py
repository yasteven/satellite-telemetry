import argparse
import http.server
import importlib.util
import io
import json
import socket
import tempfile
import threading
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("host", Path(__file__).with_name("host.py"))
host = importlib.util.module_from_spec(spec)
spec.loader.exec_module(host)


class HostTests(unittest.TestCase):
    def test_cpu_and_throttling_deltas(self):
        a = dict(monotonic=10, cpu_seconds=2, periods=100, throttled_periods=5, throttled_seconds=1)
        b = dict(
            monotonic=12, cpu_seconds=8, periods=120, throttled_periods=10, throttled_seconds=1.5
        )
        self.assertEqual(
            host.delta(a, b),
            dict(cpu_cores=3, throttled_period_percent=25, throttle_seconds_delta=0.5),
        )
        b["cpu_seconds"] = 0
        with self.assertRaises(RuntimeError):
            host.delta(a, b)

    def test_refuses_to_remove_unrelated_container(self):
        with (
            patch.object(host, "inspect", return_value={"Config": {"Labels": {}}}),
            patch.object(host, "docker") as docker,
        ):
            with self.assertRaises(RuntimeError):
                host.down(None)
            docker.assert_not_called()

    def test_checks_all_ownership_before_removing(self):
        with (
            patch.object(host, "owned", side_effect=[{}, RuntimeError("unrelated")]),
            patch.object(host, "docker") as docker,
        ):
            with self.assertRaises(RuntimeError):
                host.down(None)
            docker.assert_not_called()

    def test_direct_host_setup_has_equal_cpu_budget_and_no_gateway(self):
        info = SimpleNamespace(stdout=json.dumps({"OSType": "linux", "SecurityOptions": []}))
        with (
            patch.object(host, "socket_path", return_value="/var/run/docker.sock"),
            patch.object(host, "owned", return_value=None),
            patch.object(host, "docker", return_value=info) as docker,
            patch.object(host.socket, "socket"),
            patch.object(host.urllib.request, "build_opener") as opener,
            redirect_stdout(io.StringIO()),
        ):
            opener.return_value.open.return_value.__enter__.return_value.status = 200
            host.up(argparse.Namespace(bind="192.168.1.50", cpus=4))
            starts = [c.args for c in docker.call_args_list if c.args[0] == "run"]
            self.assertEqual(len(starts), 2)
            for call in starts:
                self.assertEqual(call[call.index("--network") + 1], "host")
                self.assertEqual(call[call.index("--cpus") + 1], "4")
                self.assertIn("SATELLITE_FEED=off", call)
                self.assertNotIn("-p", call)
                self.assertNotIn("--workers", call)
            self.assertIn("BIND_ADDR=192.168.1.50:18080", starts[0])
            self.assertIn("BIND_ADDR=192.168.1.50:18081", starts[1])

    def test_stats_http_exchange(self):
        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                self.server.seen_path = self.path
                body = json.dumps(
                    dict(
                        cpu_stats=dict(
                            cpu_usage=dict(total_usage=3500000000),
                            throttling_data=dict(
                                periods=10, throttled_periods=2, throttled_time=500000000
                            ),
                        ),
                        memory_stats=dict(usage=2048),
                    )
                ).encode()
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_args):
                pass

        with tempfile.TemporaryDirectory() as tmp:
            path = str(Path(tmp) / "docker.sock")
            with http.server.HTTPServer(("127.0.0.1", 0), Handler) as server:
                thread = threading.Thread(target=server.serve_forever)
                thread.start()
                try:

                    def connect(client):
                        client.sock = socket.create_connection(
                            server.server_address, timeout=client.timeout
                        )

                    with patch.object(host.DockerSocket, "connect", connect):
                        result = host.sample(path, "sat-tel-lan-rust")
                    self.assertEqual(result["cpu_seconds"], 3.5)
                    self.assertEqual(result["throttled_seconds"], 0.5)
                    self.assertIn("one-shot=true", server.seen_path)
                finally:
                    server.shutdown()
                    thread.join()


if __name__ == "__main__":
    unittest.main()
