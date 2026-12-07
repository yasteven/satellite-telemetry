"""Fail before load if either backend violates the shared HTTP contract."""

import json
import os
import subprocess
import sys
from datetime import UTC, datetime
from pathlib import Path

from report import save_reports, terminal

if __name__ == "__main__":
    targets = os.environ.get(
        "BENCH_TARGETS",
        "rust=http://sat-tel-rust:8080,python=http://sat-tel-python:8081",
    )
    env = {
        **os.environ,
        "TEST_TARGETS": ",".join(pair.split("=", 1)[1] for pair in targets.split(",")),
    }
    output = Path("/results") / (
        "throughput-" + datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ") + ".json"
    )
    contract = subprocess.run(
        [
            sys.executable,
            "-m",
            "pytest",
            "test_rig/test_contract.py",
            "-q",
            "-p",
            "no:cacheprovider",
        ],
        env=env,
    )
    if contract.returncode:
        failure = dict(
            status="failed",
            schemaVersion=2,
            timestamp=datetime.now(UTC).isoformat(),
            deployment=os.environ.get("BENCH_CONTEXT", "Minikube"),
            failure="API contract checks failed; throughput tests were not started.",
            configuration={},
            results=[],
        )
        save_reports(failure, output)
        save_reports(failure, output.parent / "latest.json")
        print(terminal(failure), flush=True)
        sys.exit(contract.returncode)
    result = subprocess.run(
        [
            sys.executable,
            "test_rig/throughput.py",
            "--targets",
            targets,
            "--output",
            str(output),
            *sys.argv[1:],
        ],
        env=env,
    )
    if output.exists():
        data = json.loads(output.read_text())
        if result.returncode:
            data["status"] = "failed"
            data.setdefault("failure", f"Benchmark process exited with status {result.returncode}")
        save_reports(data, output)
        save_reports(data, output.parent / "latest.json")
        print("Readable report: http://localhost:8080/benchmarks/latest.html", flush=True)
    else:
        failure = dict(
            status="failed",
            schemaVersion=2,
            timestamp=datetime.now(UTC).isoformat(),
            deployment=os.environ.get("BENCH_CONTEXT", "Minikube"),
            failure=f"Benchmark exited with status {result.returncode} without producing a report.",
            configuration={},
            results=[],
        )
        save_reports(failure, output)
        save_reports(failure, output.parent / "latest.json")
        print(terminal(failure), flush=True)
        sys.exit(result.returncode or 1)
    sys.exit(result.returncode)
