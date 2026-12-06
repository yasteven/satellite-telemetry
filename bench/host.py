"""Direct Linux LAN backend containers and out-of-band CPU/throttling monitoring.

This is host administration only. All benchmark traffic comes from bench/src.
"""

import argparse
import concurrent.futures
import csv
import http.client
import ipaddress
import json
import os
import signal
import socket
import subprocess
import sys
import time
import urllib.request
from contextlib import closing
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NAMES = ("sat-tel-lan-rust", "sat-tel-lan-python")
LABEL = "sat-tel.lan-benchmark"


def docker(*args, check=True):
    result = subprocess.run(["docker", *args], text=True, capture_output=True, cwd=ROOT)
    if check and result.returncode:
        raise RuntimeError(result.stderr.strip() or result.stdout.strip())
    return result


def inspect(name):
    result = docker("container", "inspect", name, check=False)
    if result.returncode:
        if "No such" in result.stderr:
            return None
        raise RuntimeError(result.stderr.strip())
    return json.loads(result.stdout)[0]


def owned(name):
    item = inspect(name)
    if item and (item["Config"].get("Labels") or {}).get(LABEL) != "1":
        raise RuntimeError(f"Refusing to change unrelated container {name}")
    return item


def build(_args):
    for image, file, extra in [
        (
            "sat-tel-rust:demo",
            "Dockerfile",
            ["--target", "telemetry", "--build-arg", "VITE_FULL_STACK=1"],
        ),
        ("sat-tel-python:demo", "python_backend/Dockerfile", []),
    ]:
        subprocess.run(
            ["docker", "build", "--load", "--progress=plain", "-t", image, "-f", file, *extra, "."],
            cwd=ROOT,
            check=True,
        )


def up(args):
    bind = str(ipaddress.IPv4Address(args.bind))
    if bind == "0.0.0.0":
        raise RuntimeError("Pass the Jetson's specific LAN IPv4 address with --bind")
    socket_path()  # Reject remote Docker contexts; --bind describes this host.
    info = json.loads(docker("info", "--format", "{{json .}}").stdout)
    if info["OSType"] != "linux" or any("rootless" in s for s in info.get("SecurityOptions", [])):
        raise RuntimeError(
            "Direct LAN host networking requires a local, rootful Linux Docker Engine"
        )
    for name in NAMES:
        if owned(name):
            raise RuntimeError(
                f"{name} exists. Use ./run.sh bench-host down before recreating these disposable benchmark containers."
            )
    for image in ("sat-tel-rust:demo", "sat-tel-python:demo"):
        docker("image", "inspect", image)
    # Check both local bind addresses before creating either container.
    for port in (18080, 18081):
        with socket.socket() as sock:
            sock.bind((bind, port))
    created = []
    try:
        for name, port, image in zip(
            NAMES, (18080, 18081), ("sat-tel-rust:demo", "sat-tel-python:demo")
        ):
            docker(
                "run",
                "--detach",
                "--name",
                name,
                "--label",
                f"{LABEL}=1",
                "--network",
                "host",
                "--cpus",
                str(args.cpus),
                "--memory",
                "512m",
                "--pids-limit",
                "256",
                "--read-only",
                "--tmpfs",
                "/tmp:rw,nosuid,nodev,size=64m",
                "--cap-drop",
                "ALL",
                "--security-opt",
                "no-new-privileges",
                "--no-healthcheck",
                "--log-driver",
                "local",
                "--log-opt",
                "max-size=5m",
                "--env",
                f"BIND_ADDR={bind}:{port}",
                "--env",
                "SATELLITE_FEED=off",
                "--env",
                "MAX_ENTRIES=10000",
                "--env",
                f"TOKIO_WORKER_THREADS={args.cpus}",
                "--env",
                "RUST_LOG=warn",
                image,
            )
            created.append(name)
        deadline = time.monotonic() + 30
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        for port in (18080, 18081):
            while True:
                try:
                    with opener.open(f"http://{bind}:{port}/health", timeout=2) as response:
                        if response.status == 200:
                            break
                except OSError:
                    pass
                if time.monotonic() > deadline:
                    raise RuntimeError(f"Backend on port {port} did not become ready")
                time.sleep(0.25)
    except BaseException:
        for name in created:
            logs = docker("logs", "--tail", "20", name, check=False)
            print(logs.stdout + logs.stderr, file=sys.stderr)
            docker("rm", "--force", name, check=False)
        raise
    print(f"Rust:   http://{bind}:18080   CPU allowance: {args.cpus}; Tokio workers: {args.cpus}")
    print(f"Python: http://{bind}:18081   CPU allowance: {args.cpus}; Uvicorn workers: 1")
    print("Linux host networking; no gateway, port-forward, API-server tunnel or tester pod.")
    print("Orbit feed disabled. These are separate disposable telemetry stores.")
    print(f"On the LAN tester: ./run.sh bench-lan --host {bind} --threads 12")
    print("Host CPU/throttling: ./run.sh bench-host stats  (Ctrl-C to finish)")


def down(_args):
    # Validate ownership of the entire selection before mutating anything.
    existing = [name for name in NAMES if owned(name)]
    for name in existing:
        docker("rm", "--force", name)
    print("Stopped the dedicated LAN benchmark containers.")


class DockerSocket(http.client.HTTPConnection):
    def __init__(self, path):
        super().__init__("localhost", timeout=5)
        self.path = path

    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(self.timeout)
        self.sock.connect(self.path)


def socket_path():
    endpoint = os.getenv("DOCKER_HOST")
    if not endpoint:
        endpoint = json.loads(docker("context", "inspect").stdout)[0]["Endpoints"]["docker"]["Host"]
    if not endpoint.startswith("unix://"):
        raise RuntimeError("Stats needs a local Docker Unix socket; run this command on the Jetson")
    return endpoint.removeprefix("unix://")


def sample(path, name):
    with closing(DockerSocket(path)) as client:
        # one-shot avoids waiting for Docker's internal second sample. Deltas
        # are calculated between our samples, independently for each container.
        client.request("GET", f"/containers/{name}/stats?stream=false&one-shot=true")
        reply = client.getresponse()
        if reply.status != 200:
            raise RuntimeError(f"Docker stats {name}: HTTP {reply.status}")
        data = json.loads(reply.read())
    cpu = data["cpu_stats"]
    throttle = cpu.get("throttling_data", {})
    return {
        "unix_seconds": time.time(),
        "monotonic": time.monotonic(),
        "container": name,
        "cpu_seconds": cpu["cpu_usage"]["total_usage"] / 1e9,
        "periods": throttle.get("periods", 0),
        "throttled_periods": throttle.get("throttled_periods", 0),
        "throttled_seconds": throttle.get("throttled_time", 0) / 1e9,
        "memory_bytes": data.get("memory_stats", {}).get("usage", 0),
    }


def delta(before, after):
    elapsed = after["monotonic"] - before["monotonic"]
    if elapsed <= 0 or after["cpu_seconds"] < before["cpu_seconds"]:
        raise RuntimeError("Container restarted or stats clock moved backwards")
    periods = after["periods"] - before["periods"]
    throttled = after["throttled_periods"] - before["throttled_periods"]
    return {
        "cpu_cores": (after["cpu_seconds"] - before["cpu_seconds"]) / elapsed,
        "throttled_period_percent": 100 * throttled / periods if periods > 0 else 0,
        "throttle_seconds_delta": after["throttled_seconds"] - before["throttled_seconds"],
    }


def stats(args):
    for name in NAMES:
        item = owned(name)
        if not item or not item["State"]["Running"]:
            raise RuntimeError(f"{name} is not running")
    path = socket_path()
    output = Path(args.output or f"results/lan-host-{int(time.time())}.csv")
    output.parent.mkdir(parents=True, exist_ok=True)
    previous = {}
    stopping = False

    def stop(_signum, _frame):
        nonlocal stopping
        stopping = True

    signal.signal(signal.SIGINT, stop)
    signal.signal(signal.SIGTERM, stop)
    fields = [
        "unix_seconds",
        "container",
        "cpu_seconds",
        "periods",
        "throttled_periods",
        "throttled_seconds",
        "memory_bytes",
        "cpu_cores",
        "throttled_period_percent",
        "throttle_seconds_delta",
    ]
    print(f"Recording server CPU/throttling to {output}; 1.00 CPU cores = one fully busy core.")
    print("Throttled periods % = scheduler periods in which the container hit its CPU quota.")
    with (
        output.open("w", newline="") as file,
        concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool,
    ):
        writer = csv.DictWriter(file, fieldnames=fields, extrasaction="ignore")
        writer.writeheader()
        while not stopping:
            start = time.monotonic()
            snapshots = list(pool.map(lambda name: sample(path, name), NAMES))
            line = []
            for after in snapshots:
                name = after["container"]
                if name in previous:
                    d = delta(previous[name], after)
                    writer.writerow({**after, **d})
                    line.append(
                        f"{name.removeprefix('sat-tel-lan-')}: {d['cpu_cores']:.2f} cores / quota hit {d['throttled_period_percent']:.1f}% / {after['memory_bytes'] / 1024**2:.0f} MiB"
                    )
                previous[name] = after
            if line:
                print(" | ".join(line), flush=True)
                file.flush()
            remaining = args.interval - (time.monotonic() - start)
            if remaining > 0 and not stopping:
                time.sleep(remaining)
    print(f"Saved {output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("build", help="build the two backend images with host Docker").set_defaults(
        action=build
    )
    start = sub.add_parser("up", help="start dedicated direct LAN backend containers")
    start.add_argument("--bind", required=True, help="Jetson LAN IPv4 address")
    start.add_argument("--cpus", type=int, choices=range(1, 65), default=4)
    start.set_defaults(action=up)
    sub.add_parser("down", help="remove only this helper's benchmark containers").set_defaults(
        action=down
    )
    watch = sub.add_parser("stats", help="human-readable server CPU and quota monitoring")
    watch.add_argument("--interval", type=float, default=2)
    watch.add_argument("--output")
    watch.set_defaults(action=stats)
    args = parser.parse_args()
    if getattr(args, "interval", 2) < 0.25 or getattr(args, "interval", 2) > 60:
        parser.error("--interval must be 0.25..60 seconds")
    try:
        args.action(args)
    except (
        OSError,
        ValueError,
        RuntimeError,
        subprocess.CalledProcessError,
        http.client.HTTPException,
    ) as error:
        parser.exit(1, f"ERROR: {error}\n")


if __name__ == "__main__":
    main()
