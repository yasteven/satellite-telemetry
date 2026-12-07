"""Native LAN tester access to the existing Minikube API pods.

Only NodePort Services and narrowly scoped kernel forwarding rules are added.
There is no test Job, replacement backend, HTTP proxy or API-server data tunnel.
Run as the normal Minikube user; sudo is used only for iptables.
"""

import argparse
import concurrent.futures
import csv
import ipaddress
import json
import os
import re
import signal
import socket
import subprocess
import sys
import time
import urllib.request
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NS = "sat-tel"
LABEL = "sat-tel.lan-access"
APPS = {"rust": 8080, "python": 8081}
PROFILE = os.environ.get("MINIKUBE_PROFILE", "sat-tel")


def command(args, *, payload=None, check=True):
    result = subprocess.run(args, input=payload, cwd=ROOT, text=True, capture_output=True)
    if check and result.returncode:
        raise RuntimeError(
            f"{' '.join(args[:7])}: {result.stderr.strip() or result.stdout.strip()}"
        )
    return result


def mk(*args, **kwargs):
    return command(["minikube", "-p", PROFILE, *args], **kwargs)


def kube(*args, **kwargs):
    return mk("kubectl", "--", "-n", NS, *args, **kwargs)


def resource(kind, name, optional=False):
    args = ["get", kind, name, "-o", "json"]
    if optional:
        args.append("--ignore-not-found")
    text = kube(*args).stdout.strip()
    return json.loads(text) if text else None


def ipv4(value):
    address = ipaddress.IPv4Address(value)
    if (
        address.is_unspecified
        or address.is_loopback
        or address.is_multicast
        or address.is_link_local
        or int(address) == 0xFFFFFFFF
    ):
        raise ValueError("Use a unicast LAN IPv4 address")
    return str(address)


def state_path():
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,62}", PROFILE):
        raise ValueError("Unsupported Minikube profile name")
    return ROOT / "info" / f"minikube-lan-{PROFILE}.json"


def validate_state(state):
    if state.get("version") != 1 or state.get("profile") != PROFILE:
        raise RuntimeError("LAN state does not match this Minikube profile")
    for key in ("bind", "client", "node"):
        state[key] = ipv4(state[key])
    if len({state["bind"], state["client"], state["node"]}) != 3:
        raise ValueError("Jetson, tester and Minikube node addresses must differ")
    if not re.fullmatch(r"[0-9a-f]{32}", state["token"]):
        raise ValueError("Invalid LAN state token")
    if set(state["services"]) != set(APPS):
        raise ValueError("Invalid LAN service selection")
    for service in state["services"].values():
        if type(service["nodePort"]) is not int or not 30000 <= service["nodePort"] <= 32767:
            raise ValueError("Expected the standard Minikube NodePort range 30000..32767")
        if not re.fullmatch(r"[0-9a-f-]{36}", service["uid"]):
            raise ValueError("Invalid Kubernetes Service UID")
    return state


def read_state():
    path = state_path()
    return validate_state(json.loads(path.read_text())) if path.exists() else None


def save_state(state):
    path = state_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(".tmp")
    temporary.write_text(json.dumps(state, indent=2) + "\n")
    temporary.replace(path)


def root_prefix():
    return [] if os.geteuid() == 0 else ["sudo", "-n"]


def root_ready(check_network=True):
    if os.geteuid() != 0:
        print(
            "sudo is needed for the two LAN port mappings; Minikube stays under your normal user.",
            flush=True,
        )
        # Leave the terminal attached for the normal sudo password prompt.
        subprocess.run(["sudo", "-v"], check=True)
    if not check_network:
        return
    for table, chain in (("filter", "DOCKER-USER"), ("nat", "PREROUTING"), ("nat", "POSTROUTING")):
        command([*root_prefix(), "iptables", "-w", "5", "-t", table, "-S", chain])
    # Docker must actually consult DOCKER-USER; a stale chain is insufficient.
    command([*root_prefix(), "iptables", "-w", "5", "-C", "FORWARD", "-j", "DOCKER-USER"])
    if Path("/proc/sys/net/ipv4/ip_forward").read_text().strip() != "1":
        raise RuntimeError(
            "IPv4 forwarding is off. Enable it on the Docker host with sudo sysctl -w net.ipv4.ip_forward=1, then rerun."
        )


def rules(state):
    """Reconstruct fixed rule templates; never execute command text from state."""
    validate_state(state)
    result = []
    for app, service in state["services"].items():
        # Explicit app mapping makes file key order irrelevant.
        local = str(18080 if app == "rust" else 18081)
        remote = str(service["nodePort"])
        comment = ["-m", "comment", "--comment", f"sat-tel-lan:{state['token']}:{app}"]
        forward = ["-p", "tcp", "-s", state["client"], "-d", state["node"], "--dport", remote]
        original = [
            "-m",
            "conntrack",
            "--ctorigsrc",
            state["client"],
            "--ctorigdst",
            state["bind"],
            "--ctorigdstport",
            local,
        ]
        # Install allowances and return-path SNAT before making the LAN port live.
        result.append(
            (
                "filter",
                "DOCKER-USER",
                [*forward, *original, "--ctstate", "NEW,ESTABLISHED", *comment, "-j", "ACCEPT"],
            )
        )
        result.append(
            (
                "filter",
                "DOCKER-USER",
                [
                    "-p",
                    "tcp",
                    "-s",
                    state["node"],
                    "--sport",
                    remote,
                    "-d",
                    state["client"],
                    *original,
                    "--ctstate",
                    "ESTABLISHED",
                    *comment,
                    "-j",
                    "ACCEPT",
                ],
            )
        )
        result.append(("nat", "POSTROUTING", [*forward, *original, *comment, "-j", "MASQUERADE"]))
        result.append(
            (
                "nat",
                "PREROUTING",
                [
                    "-p",
                    "tcp",
                    "-s",
                    state["client"],
                    "-d",
                    state["bind"],
                    "--dport",
                    local,
                    *comment,
                    "-j",
                    "DNAT",
                    "--to-destination",
                    f"{state['node']}:{remote}",
                ],
            )
        )
    return result


def iptables(operation, rule):
    table, chain, match = rule
    return command(
        [
            *root_prefix(),
            "iptables",
            "-w",
            "5",
            "-t",
            table,
            operation,
            chain,
            *(["1"] if operation == "-I" else []),
            *match,
        ],
        check=False,
    )


def rule_exists(rule):
    result = iptables("-C", rule)
    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr.strip())
    return result.returncode == 0


def remove_rules(state):
    # Remove LAN DNAT first, then the matching forwarding/SNAT rules.
    for rule in reversed(rules(state)):
        if rule_exists(rule):
            result = iptables("-D", rule)
            if result.returncode:
                raise RuntimeError(result.stderr.strip())


def service_manifest(app):
    return {
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": {"name": f"sat-tel-lan-{app}", "namespace": NS, "labels": {LABEL: PROFILE}},
        "spec": {
            "type": "NodePort",
            "externalTrafficPolicy": "Cluster",
            "selector": {"app": f"sat-tel-{app}"},
            "ports": [{"name": "http", "protocol": "TCP", "port": APPS[app], "targetPort": "http"}],
        },
    }


def check_service(app, service):
    wanted = service_manifest(app)
    spec = service["spec"]
    if (
        (service["metadata"].get("labels") or {}).get(LABEL) != PROFILE
        or spec.get("type") != "NodePort"
        or spec.get("selector") != wanted["spec"]["selector"]
        or len(spec.get("ports", [])) != 1
        or any(
            spec["ports"][0].get(key) != value for key, value in wanted["spec"]["ports"][0].items()
        )
    ):
        raise RuntimeError(f"Refusing unrelated or modified Service sat-tel-lan-{app}")
    return {"uid": service["metadata"]["uid"], "nodePort": spec["ports"][0]["nodePort"]}


def configuration(app):
    deployment = resource("deployment", "sat-tel-" + app)
    containers = deployment["spec"]["template"]["spec"]["containers"]
    container = next(c for c in containers if c["name"] == app)
    return container


def configure_cpus(cpus):
    # No legacy Job is launched. Reject an already-running rig so it cannot
    # compete with the separate LAN tester.
    job = resource("job", "sat-tel-throughput", optional=True)
    if job and not any(
        c.get("type") in ("Complete", "Failed") and c.get("status") == "True"
        for c in job.get("status", {}).get("conditions", [])
    ):
        raise RuntimeError(
            "The old throughput Job is still active. Let it finish before the LAN test."
        )
    for app in APPS:
        configuration(app)
    print(
        f"Checking {cpus}-CPU API allowances inside Kubernetes; a changed setting restarts that API.",
        flush=True,
    )
    for app in APPS:
        container = {
            "name": app,
            "resources": {"requests": {"cpu": "500m"}, "limits": {"cpu": str(cpus)}},
        }
        if app == "rust":
            container["env"] = [{"name": "TOKIO_WORKER_THREADS", "value": str(cpus)}]
        patch = {"spec": {"template": {"spec": {"containers": [container]}}}}
        kube("patch", "deployment", "sat-tel-" + app, "--type=strategic", "-p", json.dumps(patch))
        kube("rollout", "status", "deployment/sat-tel-" + app, "--timeout=300s")
        actual = configuration(app).get("resources", {}).get("limits", {}).get("cpu")
        if actual not in (str(cpus), str(cpus * 1000) + "m"):
            raise RuntimeError(f"{app} CPU allowance did not apply")


def health(node, services):
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    for service in services.values():
        url = f"http://{node}:{service['nodePort']}/health"
        deadline = time.monotonic() + 30
        while True:
            try:
                with opener.open(url, timeout=2) as reply:
                    if reply.status == 200:
                        break
            except OSError:
                pass
            if time.monotonic() >= deadline:
                raise RuntimeError(f"NodePort is not reachable from the Jetson: {url}")
            time.sleep(0.3)


def up(args):
    bind, client = ipv4(args.bind), ipv4(args.client)
    if bind == client:
        raise ValueError("Jetson and tester addresses must differ")
    node = ipv4(mk("ip").stdout.strip())
    old = read_state()
    if old and any(
        old[key] != value for key, value in (("bind", bind), ("client", client), ("node", node))
    ):
        raise RuntimeError(
            "Saved LAN mapping has different addresses. Run minikube-lan down before changing them."
        )
    # Confirm a local Docker-driver node, not a remote Docker context or other VM.
    endpoint = os.environ.get("DOCKER_HOST")
    if not endpoint:
        endpoint = json.loads(command(["docker", "context", "inspect"]).stdout)[0]["Endpoints"][
            "docker"
        ]["Host"]
    if not endpoint.startswith("unix://"):
        raise RuntimeError("Run LAN access setup on the Jetson using its local Docker context")
    info = json.loads(command(["docker", "inspect", PROFILE]).stdout)[0]
    if (info["Config"].get("Labels") or {}).get("name.minikube.sigs.k8s.io") != PROFILE or not info[
        "State"
    ]["Running"]:
        raise RuntimeError("Expected the existing running Docker Minikube node")
    node_ips = {n.get("IPAddress") for n in info["NetworkSettings"]["Networks"].values()}
    if node not in node_ips:
        raise RuntimeError("Minikube node IP does not match the local Docker node")
    cpu = info["HostConfig"]
    limit = (
        cpu.get("NanoCpus", 0) / 1e9
        if cpu.get("NanoCpus", 0)
        else (
            cpu["CpuQuota"] / (cpu.get("CpuPeriod") or 100000)
            if cpu.get("CpuQuota", 0) > 0
            else None
        )
    )
    print(f"Existing Minikube node CPU ceiling: {limit if limit else 'unlimited'}")
    if limit is not None and limit < args.cpus:
        raise RuntimeError("Minikube's outer CPU quota is below the requested API allowance")
    # Also detects leftover bench-host containers before touching Kubernetes.
    for port in (18080, 18081):
        try:
            with socket.socket() as sock:
                sock.bind((bind, port))
        except OSError as error:
            raise RuntimeError(
                f"Cannot use {bind}:{port}: {error}. If the earlier standalone helper was used, run ./run.sh bench-host down."
            ) from error
    root_ready()
    configure_cpus(args.cpus)
    created, added = [], []
    state = None
    try:
        services = {}
        for app in APPS:
            name = "sat-tel-lan-" + app
            service = resource("service", name, optional=True)
            if service is None:
                service = json.loads(
                    kube(
                        "create", "-f", "-", "-o", "json", payload=json.dumps(service_manifest(app))
                    ).stdout
                )
                created.append((app, service["metadata"]["uid"]))
            services[app] = check_service(app, service)
        state = validate_state(
            {
                "version": 1,
                "profile": PROFILE,
                "bind": bind,
                "client": client,
                "node": node,
                "token": old["token"] if old else uuid.uuid4().hex,
                "services": services,
            }
        )
        if old and old != state:
            raise RuntimeError(
                "NodePort Services changed since setup. Run minikube-lan down before reconnecting."
            )
        health(node, services)
        save_state(state)  # Recovery information exists before the first root mutation.
        for rule in rules(state):
            if not rule_exists(rule):
                result = iptables("-I", rule)
                if result.returncode:
                    raise RuntimeError(result.stderr.strip())
                added.append(rule)
    except BaseException:
        rollback_ok = True
        if not old and state is not None:
            # Recheck every tagged rule: a signal may arrive after iptables
            # succeeds but before it is appended to the in-process journal.
            try:
                remove_rules(state)
            except (OSError, RuntimeError):
                rollback_ok = False
        else:
            for rule in reversed(added):
                rollback_ok &= iptables("-D", rule).returncode == 0
        if rollback_ok:
            for app, uid in created:
                service = resource("service", "sat-tel-lan-" + app, optional=True)
                if service and check_service(app, service)["uid"] == uid:
                    rollback_ok &= (
                        kube("delete", "service", "sat-tel-lan-" + app, check=False).returncode == 0
                    )
        else:
            # Keep NodePorts reserved while any stale mapping may still exist.
            print(
                "Network cleanup was incomplete; preserved Services and recovery state. Run ./run.sh minikube-lan down after restoring firewall access.",
                file=sys.stderr,
            )
        if not old and rollback_ok:
            state_path().unlink(missing_ok=True)
        raise
    show(state)


def show(state):
    print("Existing Kubernetes backends; native load source on the separate LAN machine.")
    for app in APPS:
        port = 18080 if app == "rust" else 18081
        print(
            f"{app:6} http://{state['bind']}:{port} -> Minikube {state['node']}:{state['services'][app]['nodePort']} -> sat-tel-{app} pod"
        )
    print(f"Only tester IP {state['client']} matches these LAN mappings.")
    print(f"On the tester: ./run.sh bench-lan --host {state['bind']} --threads 12")
    print("On the Jetson: ./run.sh minikube-lan stats")


def down(_args):
    state = read_state()
    if not state:
        print("No saved LAN mappings for this profile.")
        return
    root_ready(check_network=False)
    remove_rules(state)
    for app in APPS:
        service = resource("service", "sat-tel-lan-" + app, optional=True)
        if service:
            observed = check_service(app, service)
            if observed["uid"] != state["services"][app]["uid"]:
                raise RuntimeError(f"Service identity changed for {app}; not deleting it")
            kube("delete", "service", "sat-tel-lan-" + app)
    state_path().unlink()
    print(
        "Removed only LAN access rules and their two NodePort Services. Backend deployments remain in Kubernetes."
    )


CGROUP_READ = """if [ -r /sys/fs/cgroup/cpu.stat ]; then
cat /sys/fs/cgroup/cpu.stat
else
for base in /sys/fs/cgroup/cpu /sys/fs/cgroup/cpu,cpuacct; do
  if [ -r "$base/cpu.stat" ]; then cat "$base/cpu.stat"; break; fi
done
for base in /sys/fs/cgroup/cpuacct /sys/fs/cgroup/cpu,cpuacct; do
  if [ -r "$base/cpuacct.usage" ]; then
    printf 'usage_nsec '; cat "$base/cpuacct.usage"; break
  fi
done
fi"""


def parse_cpu(text):
    values = dict(line.split() for line in text.splitlines() if line.strip())
    scale, field = (1e6, "usage_usec") if "usage_usec" in values else (1e9, "usage_nsec")
    return {
        "cpu_seconds": int(values[field]) / scale,
        "periods": int(values["nr_periods"]),
        "throttled_periods": int(values["nr_throttled"]),
        "throttled_seconds": int(
            values["throttled_usec"] if "throttled_usec" in values else values["throttled_time"]
        )
        / (1e6 if "throttled_usec" in values else 1e9),
    }


def sample(app):
    pods = json.loads(kube("get", "pods", "-l", f"app=sat-tel-{app}", "-o", "json").stdout)
    ready = [
        p
        for p in pods["items"]
        if p["metadata"].get("deletionTimestamp") is None
        and p.get("status", {}).get("phase") == "Running"
        and any(
            c.get("type") == "Ready" and c.get("status") == "True"
            for c in p.get("status", {}).get("conditions", [])
        )
    ]
    if len(ready) != 1:
        raise RuntimeError(f"Expected one ready {app} pod")
    pod = ready[0]
    status = next(s for s in pod["status"]["containerStatuses"] if s["name"] == app)
    text = kube("exec", pod["metadata"]["name"], "-c", app, "--", "sh", "-c", CGROUP_READ).stdout
    return {
        "unix_seconds": time.time(),
        "monotonic": time.monotonic(),
        "backend": app,
        "container": status["containerID"],
        **parse_cpu(text),
    }


def stats(args):
    stopping = False

    def stop(_signal, _frame):
        nonlocal stopping
        stopping = True

    signal.signal(signal.SIGINT, stop)
    signal.signal(signal.SIGTERM, stop)
    output = ROOT / "results" / f"kube-lan-host-{int(time.time())}.csv"
    output.parent.mkdir(parents=True, exist_ok=True)
    previous = {}
    print(f"Reading API container cgroups out of band every {args.interval}s; saving {output}")
    print(
        "1.00 cores = one fully busy CPU. Quota hit % counts scheduling periods, not thermal throttling."
    )
    fields = [
        "unix_seconds",
        "backend",
        "container",
        "cpu_seconds",
        "periods",
        "throttled_periods",
        "throttled_seconds",
        "cpu_cores",
        "quota_hit_percent",
    ]
    with (
        output.open("w", newline="") as file,
        concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool,
    ):
        writer = csv.DictWriter(file, fieldnames=fields, extrasaction="ignore")
        writer.writeheader()
        while not stopping:
            start = time.monotonic()
            line = []
            try:
                snapshots = list(pool.map(sample, APPS))
            except (OSError, RuntimeError):
                if stopping:
                    break
                raise
            for current in snapshots:
                app = current["backend"]
                old = previous.get(app)
                if old and old["container"] == current["container"]:
                    elapsed = current["monotonic"] - old["monotonic"]
                    periods = current["periods"] - old["periods"]
                    cores = (current["cpu_seconds"] - old["cpu_seconds"]) / elapsed
                    quota = (
                        100 * (current["throttled_periods"] - old["throttled_periods"]) / periods
                        if periods
                        else 0
                    )
                    writer.writerow({**current, "cpu_cores": cores, "quota_hit_percent": quota})
                    line.append(f"{app}: {cores:.2f} cores / quota hit {quota:.1f}%")
                previous[app] = current
            if line:
                print(" | ".join(line), flush=True)
                file.flush()
            delay = args.interval - (time.monotonic() - start)
            if delay > 0 and not stopping:
                time.sleep(delay)
    print(f"Saved {output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="operation", required=True)
    start = sub.add_parser("up")
    start.add_argument("--bind", required=True, help="Jetson LAN IPv4")
    start.add_argument("--client", required=True, help="separate tester LAN IPv4")
    start.add_argument("--cpus", type=int, choices=range(1, 65), default=4)
    start.set_defaults(action=up)
    sub.add_parser("down").set_defaults(action=down)
    monitor = sub.add_parser("stats")
    monitor.add_argument("--interval", type=float, default=5)
    monitor.set_defaults(action=stats)
    status = sub.add_parser("status")
    status.set_defaults(
        action=lambda _args: show(read_state()) if read_state() else print("No saved LAN mapping.")
    )
    args = parser.parse_args()
    try:
        state_path()
        if not 1 <= getattr(args, "interval", 5) <= 60:
            raise ValueError("--interval must be 1..60 seconds")
        args.action(args)
    except (OSError, ValueError, RuntimeError, KeyError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"ERROR: {error}\n")


if __name__ == "__main__":
    main()
