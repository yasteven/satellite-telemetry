"""Own local test processes and temporary recording data, then always stop them."""

import contextlib
import os
import subprocess
import sys
import tempfile
import time
from functools import partial
from pathlib import Path

import httpx

get = partial(httpx.get, trust_env=False)
delete = partial(httpx.delete, trust_env=False)


ROOT = Path(__file__).resolve().parents[1]


@contextlib.contextmanager
def services(release=False):
    processes = []
    with tempfile.TemporaryDirectory(prefix="sat-tel-tests-") as temporary:
        env = {
            **os.environ,
            "SATELLITE_FEED": "demo",
            "TOKIO_WORKER_THREADS": "1",
            "FRONTEND_DIR": str(ROOT / "frontend/dist"),
            "PYTHONPATH": str(ROOT / "python_backend"),
            "RECORDING_DIR": temporary,
            "RECORDING_ORIGIN": "http://localhost:8080",
        }
        env.pop("SATELLITE_CSV", None)
        build = "release" if release else "debug"
        commands = [
            (
                [str(ROOT / f"target/{build}/satellite-telemetry")],
                {"BIND_ADDR": "127.0.0.1:18080"},
            ),
            ([sys.executable, "-m", "sattel"], {"BIND_ADDR": "127.0.0.1:18081"}),
            (
                [str(ROOT / f"target/{build}/sat-tel-recorder")],
                {"RECORDING_BIND_ADDR": "127.0.0.1:18090"},
            ),
        ]
        try:
            for command, extra in commands:
                processes.append(subprocess.Popen(command, cwd=ROOT, env={**env, **extra}))
            for port in (18080, 18081, 18090):
                deadline = time.monotonic() + 20
                while True:
                    if any(p.poll() is not None for p in processes):
                        raise RuntimeError("A test service exited during startup")
                    try:
                        get(f"http://127.0.0.1:{port}/health", timeout=0.5).raise_for_status()
                        break
                    except httpx.HTTPError:
                        if time.monotonic() > deadline:
                            raise RuntimeError(f"Service {port} did not start") from None
                        time.sleep(0.1)
            yield temporary
        finally:
            for process in processes:
                if process.poll() is None:
                    process.terminate()
            for process in processes:
                try:
                    process.wait(timeout=12)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()


if __name__ == "__main__":
    with services("--release" in sys.argv):
        if "--bench" in sys.argv:
            command = [
                sys.executable,
                str(ROOT / "test_rig/throughput.py"),
                *[arg for arg in sys.argv[1:] if arg not in ("--release", "--bench")],
            ]
        else:
            command = [
                sys.executable,
                "-m",
                "pytest",
                "test_rig/test_contract.py",
                "test_rig/test_recordings.py",
                "-q",
            ]
        result = subprocess.run(command, cwd=ROOT)
    sys.exit(result.returncode)
