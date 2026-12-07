"""Bounded closed-loop HTTP benchmark. Same data, connections and work per target."""

import argparse
import asyncio
import os
import platform
import time
from array import array
from collections import Counter
from datetime import UTC, datetime
from uuid import uuid4

import httpx
from report import save_reports, terminal

BODY = dict(timestamp="2026-12-04T20:00:00Z", altitude=420.0, velocity=7.66, status="healthy")


async def trial(client, prefix, ids, workload, concurrency, seconds):
    samples = array("d")
    statuses = Counter()
    failures = []
    successes = 0
    cpu_start = time.process_time()
    start = time.perf_counter()
    deadline = start + seconds

    async def request(method, path, expected, **kwargs):
        nonlocal successes
        before = time.perf_counter()
        try:
            response = await client.request(method, path, **kwargs)
            statuses[str(response.status_code)] += 1
            if response.status_code != expected:
                if len(failures) < 5:
                    failures.append(f"{method} {path}: {response.status_code}")
                return None
            successes += 1
            return response
        except httpx.HTTPError as error:
            statuses["transport_error"] += 1
            if len(failures) < 5:
                failures.append(str(error))
            return None
        finally:
            if len(samples) < 5_000_000:
                samples.append((time.perf_counter() - before) * 1000)

    async def worker(index):
        turn = index
        while time.perf_counter() < deadline and len(samples) < 5_000_000:
            if workload == "filtered_list":
                await request(
                    "GET",
                    "/telemetry",
                    200,
                    params=dict(
                        satelliteId=prefix + str(turn % 10),
                        status="healthy",
                        limit=20,
                        offset=0,
                        sortBy="altitude",
                        order="desc",
                    ),
                )
            elif workload == "get_one":
                await request("GET", "/telemetry/" + ids[turn % len(ids)], 200)
            else:
                response = await request(
                    "POST",
                    "/telemetry",
                    201,
                    json={**BODY, "satelliteId": prefix + "write"},
                )
                if response is not None:
                    id = response.json()["id"]
                    await request("GET", "/telemetry/" + id, 200)
                    await request("DELETE", "/telemetry/" + id, 204)
            turn += 1

    await asyncio.gather(*(worker(i) for i in range(concurrency)))
    elapsed = time.perf_counter() - start
    client_cpu = time.process_time() - cpu_start
    samples = sorted(samples)

    def percentile(p):
        return (
            round(samples[min(len(samples) - 1, int((len(samples) - 1) * p))], 3)
            if samples
            else None
        )

    count = sum(statuses.values())
    success = successes
    return dict(
        workload=workload,
        concurrency=concurrency,
        seconds=round(elapsed, 3),
        requests=count,
        successfulRequests=success,
        errors=count - success,
        successfulRequestsPerSecond=round(success / elapsed, 2),
        latencyMs=dict(p50=percentile(0.50), p95=percentile(0.95), p99=percentile(0.99)),
        statusCounts=dict(statuses),
        failureExamples=failures,
        sampleLimitReached=len(samples) >= 5_000_000,
        clientCpuSeconds=round(client_cpu, 3),
        clientCpuPercentOfOneCore=round(client_cpu / elapsed * 100, 1),
    )


async def benchmark(args):
    targets = [part.split("=", 1) for part in args.targets.split(",")]
    if len({name for name, _ in targets}) != len(targets):
        raise ValueError("Target labels must be unique")
    output = dict(
        deployment=os.getenv("BENCH_CONTEXT", "local services; no container CPU isolation"),
        schemaVersion=2,
        status="running",
        timestamp=datetime.now(UTC).isoformat(),
        rig=dict(
            python=platform.python_version(),
            platform=platform.platform(),
            cpuCount=os.cpu_count(),
        ),
        configuration=vars(args),
        methodology="Sequential targets; alternating order by repeat; keep-alive; closed-loop clients; per-request latency including failures; setup/warmup excluded; elapsed includes in-flight drain; no GPU or orbit propagation workload",
        results=[],
    )
    save_reports(output, args.output)
    try:
        await benchmark_targets(args, targets, output)
        failed = any(r["errors"] or r["sampleLimitReached"] for r in output["results"])
        output["status"] = "failed" if failed else "complete"
        return 1 if failed else 0
    except BaseException as error:
        output["status"] = "failed"
        output["failure"] = str(error) or type(error).__name__
        raise
    finally:
        save_reports(output, args.output)
        print(terminal(output), flush=True)


async def benchmark_targets(args, targets, output):
    for repeat in range(args.repeats):
        order = targets if repeat % 2 == 0 else list(reversed(targets))
        for name, url in order:
            limits = httpx.Limits(
                max_connections=max(args.concurrency),
                max_keepalive_connections=max(args.concurrency),
            )
            async with httpx.AsyncClient(
                base_url=url, timeout=5, limits=limits, trust_env=False
            ) as client:
                (await client.get("/health")).raise_for_status()
                prefix = "BENCH-" + uuid4().hex[:10] + "-"
                ids = []
                try:
                    for n in range(args.entries):
                        response = await client.post(
                            "/telemetry",
                            json={
                                **BODY,
                                "satelliteId": prefix + str(n % 10),
                                "altitude": 400 + n,
                                "velocity": 7 + n / 1000,
                            },
                        )
                        response.raise_for_status()
                        ids.append(response.json()["id"])
                    for workload in ("get_one", "filtered_list", "crud"):
                        for concurrency in args.concurrency:
                            warmup = await trial(
                                client, prefix, ids, workload, concurrency, args.warmup
                            )
                            if warmup["errors"]:
                                raise RuntimeError(
                                    f"{name} warmup failed: {warmup['failureExamples']}"
                                )
                            result = await trial(
                                client, prefix, ids, workload, concurrency, args.seconds
                            )
                            result.update(target=name, repeat=repeat + 1)
                            output["results"].append(result)
                            print(
                                f"{name.upper():6} round {repeat + 1}/{args.repeats} | "
                                f"{workload:13} | {concurrency:3} clients | "
                                f"{result['successfulRequestsPerSecond']:9,.1f} req/s | "
                                f"p95 {result['latencyMs']['p95']} ms | "
                                f"{result['errors']} errors | "
                                f"client {result['clientCpuPercentOfOneCore']:.1f}% of one core",
                                flush=True,
                            )
                            save_reports(output, args.output)
                finally:
                    # Delete only this run's names, including orphaned CRUD writes.
                    for suffix in [str(n) for n in range(10)] + ["write"]:
                        response = await client.get(
                            "/telemetry", params={"satelliteId": prefix + suffix}
                        )
                        response.raise_for_status()
                        for item in response.json():
                            (await client.delete("/telemetry/" + item["id"])).raise_for_status()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--targets",
        default=os.getenv(
            "BENCH_TARGETS", "rust=http://127.0.0.1:18080,python=http://127.0.0.1:18081"
        ),
    )
    parser.add_argument("--concurrency", type=int, nargs="+", default=[8, 32])
    parser.add_argument("--seconds", type=float, default=10)
    parser.add_argument("--warmup", type=float, default=2)
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--entries", type=int, default=200)
    parser.add_argument("--output", default="results/throughput.json")
    args = parser.parse_args()
    if not (
        all(1 <= n <= 128 for n in args.concurrency)
        and 0 < args.seconds <= 120
        and 0 <= args.warmup <= 30
        and 1 <= args.repeats <= 10
        and 10 <= args.entries <= 5000
    ):
        parser.error("Outside bounded demo limits; see --help")
    raise SystemExit(asyncio.run(benchmark(args)))
