"""Configure a repeatable CPU budget and launch/report the existing Minikube rig."""

import argparse
import json
import os
import shlex
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path

from report import save_reports, terminal

ROOT = Path(__file__).resolve().parent.parent
PROFILE = os.environ.get("MINIKUBE_PROFILE", "sat-tel")
NAMESPACE = "sat-tel"


def command(args, *, capture=False, payload=None):
    print("$ " + shlex.join(args), flush=True)
    result = subprocess.run(
        args,
        cwd=ROOT,
        input=payload,
        text=True,
        check=True,
        stdout=subprocess.PIPE if capture else None,
    )
    return result.stdout if capture else ""


def kube(args, **kwargs):
    return command(["minikube", "-p", PROFILE, "kubectl", "--", "-n", NAMESPACE, *args], **kwargs)


def resource(kind, name, *, optional=False):
    args = ["get", kind, name, "-o", "json"]
    if optional:
        args.append("--ignore-not-found")
    result = kube(args, capture=True)
    return json.loads(result) if result.strip() else None


def ensure_idle():
    job = resource("job", "sat-tel-throughput", optional=True)
    if job:
        status = job.get("status", {})
        finished = any(
            condition.get("type") in ("Complete", "Failed") and condition.get("status") == "True"
            for condition in status.get("conditions", [])
        )
        # A newly-created pending Job can have active=0. It is still in progress.
        if not finished:
            raise RuntimeError(
                "The throughput Job is still pending or running; use ./run.sh minikube-bench-logs."
            )


def docker_cpu_limit(config):
    if config.get("NanoCpus", 0) > 0:
        return config["NanoCpus"] / 1_000_000_000
    if config.get("CpuQuota", 0) > 0:
        return config["CpuQuota"] / (config.get("CpuPeriod") or 100000)
    return None


def cpu_set_count(value):
    if not value:
        return None
    cores = set()
    for part in value.split(","):
        bounds = [int(n) for n in part.split("-")]
        if len(bounds) == 1:
            cores.add(bounds[0])
        elif len(bounds) == 2 and bounds[0] <= bounds[1]:
            cores.update(range(bounds[0], bounds[1] + 1))
        else:
            raise ValueError("Cannot interpret Docker CPU affinity")
    return len(cores)


def ensure_node_budget():
    # A 4-CPU API plus the 2-CPU rig must not sit under the old 4-CPU
    # parent-container quota. Updating this existing Docker container preserves
    # the Minikube profile, images, Kubernetes state and persistent volumes.
    host_cpus = int(command(["docker", "info", "--format", "{{.NCPU}}"], capture=True).strip())
    if host_cpus < 6:
        raise RuntimeError(
            f"This local 4-CPU API / 2-CPU rig layout needs 6 host CPUs; Docker reports {host_cpus}."
        )
    node = json.loads(command(["docker", "inspect", PROFILE], capture=True))[0]
    labels = node.get("Config", {}).get("Labels") or {}
    if labels.get("name.minikube.sigs.k8s.io") != PROFILE or not node.get("State", {}).get(
        "Running"
    ):
        raise RuntimeError(
            "Expected a running, single-node Docker Minikube profile. Start the saved profile first."
        )
    config = node["HostConfig"]
    affinity = cpu_set_count(config.get("CpusetCpus", ""))
    if affinity is not None and affinity < 6:
        raise RuntimeError(
            f"Minikube is pinned to only {affinity} CPUs; adjust its CPU affinity before the test."
        )
    limit = docker_cpu_limit(config)
    if limit is not None and limit < 6:
        if config.get("NanoCpus", 0):
            command(["docker", "update", "--cpus=6", PROFILE])
        else:
            command(["docker", "update", "--cpu-period=100000", "--cpu-quota=600000", PROFILE])
        changed = json.loads(command(["docker", "inspect", PROFILE], capture=True))[0]
        updated = docker_cpu_limit(changed["HostConfig"])
        if updated is not None and updated < 6:
            raise RuntimeError(
                "Minikube's parent CPU quota is still below six; benchmark was not started."
            )


def cpu_patch(app, cpus):
    container = {
        "name": app,
        "resources": {"requests": {"cpu": "500m"}, "limits": {"cpu": str(cpus)}},
    }
    if app == "rust":
        container["env"] = [{"name": "TOKIO_WORKER_THREADS", "value": str(cpus)}]
    return {"spec": {"template": {"spec": {"containers": [container]}}}}


def api_configuration(app):
    deployment = resource("deployment", "sat-tel-" + app)
    containers = deployment["spec"]["template"]["spec"]["containers"]
    container = next(item for item in containers if item["name"] == app)
    return {
        "cpuLimit": container.get("resources", {}).get("limits", {}).get("cpu", "unlimited"),
        "memoryLimit": container.get("resources", {}).get("limits", {}).get("memory", "unlimited"),
        "threads": next(
            (
                item["value"]
                for item in container.get("env", [])
                if item["name"] == "TOKIO_WORKER_THREADS"
            ),
            "automatic",
        )
        if app == "rust"
        else "1 Uvicorn worker; process-local store",
    }


def launch(cpus):
    ensure_idle()
    # Check both deployments before changing either one.
    configurations = {app: api_configuration(app) for app in ("rust", "python")}
    if cpus is not None:
        if cpus == 4:
            ensure_node_budget()
        print(
            f"Applying a {cpus}-CPU ceiling to each API. Changed settings restart the API and reset its runtime telemetry.",
            flush=True,
        )
        for app in ("rust", "python"):
            kube(
                [
                    "patch",
                    "deployment",
                    "sat-tel-" + app,
                    "--type=strategic",
                    "-p",
                    json.dumps(cpu_patch(app, cpus)),
                ]
            )
    for app in ("rust", "python", "recorder", "gateway"):
        kube(["rollout", "status", "deployment/sat-tel-" + app, "--timeout=300s"])
    configurations = {app: api_configuration(app) for app in ("rust", "python")}
    if cpus is not None:
        for app, config in configurations.items():
            actual = str(config["cpuLimit"])
            if actual not in (str(cpus), str(cpus * 1000) + "m"):
                raise RuntimeError(
                    f"{app} has CPU limit {actual}, expected {cpus}; no benchmark launched."
                )
    job = json.loads(
        kube(
            ["create", "--dry-run=client", "-f", "deploy/k8s/throughput.yaml", "-o", "json"],
            capture=True,
        )
    )
    container = job["spec"]["template"]["spec"]["containers"][0]
    context = (
        f"Minikube; Rust limit {configurations['rust']['cpuLimit']} CPU / {configurations['rust']['memoryLimit']}, "
        f"Tokio threads {configurations['rust']['threads']}; "
        f"Python limit {configurations['python']['cpuLimit']} CPU / {configurations['python']['memoryLimit']}, "
        "1 Uvicorn worker with one process-local store; rig 2-CPU limit / 1 Python process. Sequential targets on shared CPUs."
    )
    env = {item["name"]: item for item in container.get("env", [])}
    env["BENCH_CONTEXT"] = {"name": "BENCH_CONTEXT", "value": context}
    container["env"] = list(env.values())
    kube(["delete", "job", "sat-tel-throughput", "--ignore-not-found", "--wait=true"])
    kube(["apply", "-f", "-"], payload=json.dumps(job))
    print(
        "Benchmark started. Follow the readable output with ./run.sh minikube-bench-logs",
        flush=True,
    )
    print("After completion: ./run.sh minikube-bench-report", flush=True)


def fetch_report():
    job = resource("job", "sat-tel-throughput", optional=True)
    # Log following can finish a moment before the Job controller records the
    # terminal condition. Wait briefly so the normal logs -> report flow works.
    for _ in range(15):
        if not job or any(
            c.get("type") in ("Complete", "Failed") and c.get("status") == "True"
            for c in job.get("status", {}).get("conditions", [])
        ):
            break
        time.sleep(1)
        job = resource("job", "sat-tel-throughput", optional=True)
    if job and not any(
        c.get("type") in ("Complete", "Failed") and c.get("status") == "True"
        for c in job.get("status", {}).get("conditions", [])
    ):
        raise RuntimeError(
            "The current benchmark is not finished; use ./run.sh minikube-bench-logs."
        )
    data = json.loads(
        kube(
            ["exec", "deployment/sat-tel-gateway", "--", "cat", "/results/latest.json"],
            capture=True,
        )
    )
    print(terminal(data))
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    path = ROOT / "results" / ("comparison-" + stamp + ".json")
    save_reports(data, path)
    print("\nHTML report:", path.with_suffix(".html"))
    print(
        "Browser: http://localhost:8080/benchmarks/latest.html (while ./run.sh minikube-open is running)"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=("run", "report"))
    parser.add_argument("--cpus", type=int, choices=(1, 4))
    args = parser.parse_args()
    try:
        if args.operation == "run":
            launch(args.cpus)
        else:
            fetch_report()
    except (subprocess.CalledProcessError, RuntimeError, ValueError, OSError) as error:
        parser.exit(1, f"ERROR: {error}\n")
