"""Remove standalone containers created by the superseded LAN setup only.

Backends belong in Kubernetes. Use ./run.sh minikube-lan for current setup.
"""

import json
import subprocess
import sys

NAMES = ("sat-tel-lan-rust", "sat-tel-lan-python")
LABEL = "sat-tel.lan-benchmark"


def down():
    existing = []
    for name in NAMES:
        result = subprocess.run(
            ["docker", "container", "inspect", name], text=True, capture_output=True
        )
        if result.returncode:
            if "No such" in result.stderr:
                continue
            raise RuntimeError(result.stderr.strip())
        item = json.loads(result.stdout)[0]
        if (item["Config"].get("Labels") or {}).get(LABEL) != "1":
            raise RuntimeError(f"Refusing unrelated standalone container {name}")
        existing.append(name)
    for name in existing:
        subprocess.run(["docker", "rm", "--force", name], check=True)
    print("Removed only legacy standalone benchmark containers. Kubernetes is unchanged.")


def main():
    if sys.argv[1:] != ["down"]:
        raise RuntimeError(
            "Keep the APIs in Kubernetes: use ./run.sh minikube-lan up --bind JETSON_IP --client TESTER_IP. bench-host now supports only down for cleanup of the superseded setup."
        )
    down()


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f"ERROR: {error}")
