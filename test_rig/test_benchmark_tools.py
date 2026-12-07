"""Run with: python3 -m unittest discover -s test_rig -p test_benchmark_tools.py."""

import argparse
import contextlib
import copy
import io
import json
import runpy
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import cluster
import report


def measurement(target="rust", seconds=1, successes=100, errors=0):
    return dict(
        target=target,
        repeat=1,
        workload="get_one",
        concurrency=8,
        seconds=seconds,
        requests=successes + errors,
        successfulRequests=successes,
        errors=errors,
        latencyMs=dict(p50=1, p95=2, p99=3),
        sampleLimitReached=False,
    )


def data():
    return dict(
        status="complete",
        timestamp="2026-12-06T05:09:22+00:00",
        deployment="test",
        configuration=dict(
            targets="rust=http://rust,python=http://python", repeats=1, concurrency=[8]
        ),
        results=[measurement("rust"), measurement("python")],
    )


class ReportingTests(unittest.TestCase):
    def test_contract_failure_replaces_previous_success_report(self):
        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary)
            report.save_reports(data(), destination / "latest.json")
            real_path = Path

            def routed_path(value):
                return destination if value == "/results" else real_path(value)

            job_file = Path(__file__).with_name("job.py")
            with (
                patch("pathlib.Path", side_effect=routed_path),
                patch("subprocess.run", return_value=subprocess.CompletedProcess([], 1)) as run,
                contextlib.redirect_stdout(io.StringIO()),
            ):
                with self.assertRaises(SystemExit) as stopped:
                    runpy.run_path(str(job_file), run_name="__main__")
            self.assertEqual(stopped.exception.code, 1)
            self.assertEqual(run.call_count, 1)
            saved = json.loads((destination / "latest.json").read_text())
            self.assertEqual(saved["status"], "failed")
            self.assertEqual(saved["results"], [])
            self.assertIn("FAILED / CHECK ERRORS", (destination / "latest.html").read_text())

    def test_weighted_rates_and_median_run_percentile(self):
        source = data()
        second = measurement(seconds=9, successes=180)
        second["latencyMs"]["p95"] = 10
        source["results"].append(second)
        result = report.summarize(source)[0]["rust"]
        self.assertEqual(result["rate"], 28)
        self.assertEqual(result["p95"], 6)
        self.assertEqual((result["low"], result["high"]), (20, 100))

    def test_missing_trials_cannot_claim_complete(self):
        self.assertEqual(report.run_state(data())[0], "INCOMPLETE")
        source = data()
        source["results"] = []
        for target in ("rust", "python"):
            for workload in report.WORKLOADS:
                item = measurement(target)
                item["workload"] = workload
                source["results"].append(item)
        self.assertEqual(report.run_state(source)[0], "COMPLETE")
        source["results"].append(source["results"][0])
        self.assertEqual(report.run_state(source)[0], "INCOMPLETE")

    def test_errors_suppress_speed_winner(self):
        source = data()
        source["results"][0]["errors"] = 1
        self.assertEqual(report.run_state(source)[0], "FAILED / CHECK ERRORS")
        self.assertEqual(report.summarize(source)[0]["lead"], "Errors — inspect trials")

    def test_html_escapes_external_text_and_warns_about_client_cpu(self):
        source = data()
        source["deployment"] = '<script>alert("x")</script>'
        source["results"][0]["clientCpuPercentOfOneCore"] = 97.5
        rendered = report.render_html(source)
        self.assertNotIn("<script>", rendered)
        self.assertIn("&lt;script&gt;", rendered)
        self.assertIn("Client overhead may limit", rendered)
        self.assertIn("not a pooled percentile", rendered)

    def test_save_writes_all_three_formats(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "report.json"
            report.save_reports(data(), output)
            self.assertEqual(json.loads(output.read_text()), data())
            self.assertIn("Rust req/s", output.with_suffix(".md").read_text())
            self.assertIn("<!doctype html>", output.with_suffix(".html").read_text())
            self.assertFalse(list(Path(temporary).glob("*.tmp")))


class ClusterTests(unittest.TestCase):
    def test_4cpu_patch_keeps_python_single_store_and_sets_tokio_threads(self):
        rust = cluster.cpu_patch("rust", 4)["spec"]["template"]["spec"]["containers"][0]
        python = cluster.cpu_patch("python", 4)["spec"]["template"]["spec"]["containers"][0]
        self.assertEqual(rust["resources"]["limits"]["cpu"], "4")
        self.assertEqual(python["resources"]["limits"]["cpu"], "4")
        self.assertEqual(rust["env"], [{"name": "TOKIO_WORKER_THREADS", "value": "4"}])
        self.assertNotIn("env", python)
        self.assertNotIn("replicas", cluster.cpu_patch("python", 4)["spec"])

    def test_pending_and_active_jobs_block_before_any_mutation(self):
        for job in [{"status": {}}, {"status": {"active": 1}}]:
            with (
                patch.object(cluster, "resource", return_value=job),
                patch.object(cluster, "command") as run,
            ):
                with self.assertRaisesRegex(RuntimeError, "still pending or running"):
                    cluster.launch(4)
                run.assert_not_called()

    def test_docker_quota_and_affinity_detection(self):
        self.assertEqual(cluster.docker_cpu_limit({"NanoCpus": 4_000_000_000}), 4)
        self.assertEqual(cluster.docker_cpu_limit({"CpuQuota": 400000, "CpuPeriod": 100000}), 4)
        self.assertIsNone(cluster.docker_cpu_limit({"CpuQuota": -1}))
        self.assertEqual(cluster.cpu_set_count("0-3,4,5"), 6)
        self.assertEqual(cluster.cpu_set_count("0-3,2-4"), 5)

    def test_wrong_container_is_not_resized(self):
        node = [{"Config": {"Labels": {}}, "State": {"Running": True}}]
        with patch.object(cluster, "command", side_effect=["6\n", json.dumps(node)]) as run:
            with self.assertRaisesRegex(RuntimeError, "Expected a running"):
                cluster.ensure_node_budget()
            self.assertFalse(any("update" in call.args[0] for call in run.call_args_list))

    def test_existing_node_quota_is_raised_without_deleting_profile(self):
        node = {
            "Config": {"Labels": {"name.minikube.sigs.k8s.io": cluster.PROFILE}},
            "State": {"Running": True},
            "HostConfig": {"NanoCpus": 4_000_000_000},
        }
        changed = copy.deepcopy(node)
        changed["HostConfig"]["NanoCpus"] = 6_000_000_000
        with patch.object(
            cluster, "command", side_effect=["6", json.dumps([node]), "", json.dumps([changed])]
        ) as run:
            cluster.ensure_node_budget()
            self.assertIn(
                unittest.mock.call(["docker", "update", "--cpus=6", cluster.PROFILE]),
                run.call_args_list,
            )
            self.assertFalse(any("delete" in call.args[0] for call in run.call_args_list))

    def test_launch_metadata_matches_deployment_and_patches_no_memory_limit(self):
        config = {"cpuLimit": "4", "memoryLimit": "512Mi", "threads": "4"}
        job = {"spec": {"template": {"spec": {"containers": [{"env": []}]}}}}
        calls = []

        def fake_kube(args, **kwargs):
            calls.append((args, kwargs))
            return json.dumps(job) if args[0] == "create" else ""

        with (
            patch.object(cluster, "ensure_idle"),
            patch.object(cluster, "api_configuration", return_value=config),
            patch.object(cluster, "ensure_node_budget"),
            patch.object(cluster, "kube", side_effect=fake_kube),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            cluster.launch(4)
        patches = [json.loads(args[-1]) for args, _ in calls if args[0] == "patch"]
        self.assertEqual(len(patches), 2)
        self.assertTrue(
            all(
                "memory"
                not in p["spec"]["template"]["spec"]["containers"][0]["resources"]["limits"]
                for p in patches
            )
        )
        applied = json.loads(
            next(options["payload"] for args, options in calls if args[0] == "apply")
        )
        context = applied["spec"]["template"]["spec"]["containers"][0]["env"][0]["value"]
        self.assertIn("Rust limit 4 CPU", context)
        self.assertIn("Python limit 4 CPU", context)
        self.assertIn("1 Uvicorn worker", context)


class LoadGeneratorTests(unittest.IsolatedAsyncioTestCase):
    async def test_exception_writes_an_explicit_failed_report(self):
        import throughput

        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / "results.json"
            args = argparse.Namespace(
                targets="rust=http://rust,python=http://python",
                concurrency=[1],
                seconds=0.01,
                warmup=0,
                repeats=1,
                entries=10,
                output=str(destination),
            )
            with (
                patch.object(
                    throughput, "benchmark_targets", side_effect=RuntimeError("unreachable")
                ),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                with self.assertRaisesRegex(RuntimeError, "unreachable"):
                    await throughput.benchmark(args)
            saved = json.loads(destination.read_text())
            self.assertEqual(saved["status"], "failed")
            self.assertEqual(saved["failure"], "unreachable")
            self.assertIn("FAILED / CHECK ERRORS", destination.with_suffix(".html").read_text())

    async def test_unexpected_success_status_counts_as_error(self):
        import httpx
        import throughput

        async def handler(request):
            return httpx.Response(201, json={"id": "wrong"})

        async with httpx.AsyncClient(
            base_url="http://example", transport=httpx.MockTransport(handler)
        ) as client:
            result = await throughput.trial(client, "TEST-", ["one"], "get_one", 1, 0.01)
        self.assertGreater(result["requests"], 0)
        self.assertEqual(result["successfulRequests"], 0)
        self.assertEqual(result["errors"], result["requests"])
        self.assertGreaterEqual(result["clientCpuSeconds"], 0)

    async def test_complete_benchmark_persists_readable_results_and_cleans_up(self):
        import httpx
        import throughput

        entries = {}
        next_id = 0

        async def handler(request):
            nonlocal next_id
            path = request.url.path
            if path == "/health":
                return httpx.Response(200, json={"status": "ok"})
            if path == "/telemetry" and request.method == "POST":
                next_id += 1
                item = {"id": str(next_id), **json.loads(request.content)}
                entries[item["id"]] = item
                return httpx.Response(201, json=item)
            if path == "/telemetry":
                satellite = request.url.params.get("satelliteId")
                return httpx.Response(
                    200,
                    json=[item for item in entries.values() if item["satelliteId"] == satellite],
                )
            identifier = path.rsplit("/", 1)[-1]
            if request.method == "DELETE":
                entries.pop(identifier, None)
                return httpx.Response(204)
            return httpx.Response(200, json=entries[identifier])

        client_class = httpx.AsyncClient

        def client(**kwargs):
            return client_class(**kwargs, transport=httpx.MockTransport(handler))

        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / "results.json"
            args = argparse.Namespace(
                targets="rust=http://rust,python=http://python",
                concurrency=[1],
                seconds=0.01,
                warmup=0,
                repeats=1,
                entries=10,
                output=str(destination),
            )
            log = io.StringIO()
            with (
                patch.object(throughput.httpx, "AsyncClient", side_effect=client),
                contextlib.redirect_stdout(log),
            ):
                result = await throughput.benchmark(args)
            self.assertEqual(result, 0)
            saved = json.loads(destination.read_text())
            self.assertEqual(report.run_state(saved)[0], "COMPLETE")
            self.assertEqual(len(saved["results"]), 6)
            self.assertEqual(entries, {})
            self.assertIn("Rust req/s", log.getvalue())
            self.assertIn("<!doctype html>", destination.with_suffix(".html").read_text())


if __name__ == "__main__":
    unittest.main()
