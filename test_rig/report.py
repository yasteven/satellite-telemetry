"""Human-readable benchmark reports; standard library, also works on Python 3.10."""

import argparse
import html
import json
import math
import statistics
from collections import defaultdict
from pathlib import Path

WORKLOADS = {
    "get_one": "Fetch one reading",
    "filtered_list": "Filter and sort readings",
    "crud": "Create / fetch / delete",
}


def number(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        raise ValueError("Report contains a non-finite or invalid measurement")
    return value


def summarize(data):
    groups = defaultdict(list)
    for result in data.get("results", []):
        for key in ("seconds", "requests", "successfulRequests", "errors"):
            if number(result[key]) < 0:
                raise ValueError("Negative benchmark measurement")
        if result["seconds"] <= 0:
            raise ValueError("Trial duration must be positive")
        groups[(result["workload"], result["concurrency"], result["target"])].append(result)
    rows = []
    keys = sorted(
        {(workload, concurrency) for workload, concurrency, _ in groups},
        key=lambda key: (list(WORKLOADS).index(key[0]) if key[0] in WORKLOADS else 99, key[1]),
    )
    for workload, concurrency in keys:
        row = {"workload": workload, "clients": concurrency}
        for target in ("rust", "python"):
            trials = groups[(workload, concurrency, target)]
            if not trials:
                row[target] = None
                continue
            rates = [r["successfulRequests"] / r["seconds"] for r in trials]
            p95 = [
                number(r["latencyMs"]["p95"]) for r in trials if r["latencyMs"]["p95"] is not None
            ]
            row[target] = {
                "rate": sum(r["successfulRequests"] for r in trials)
                / sum(r["seconds"] for r in trials),
                "low": min(rates),
                "high": max(rates),
                "p95": statistics.median(p95) if p95 else None,
                "errors": sum(r["errors"] for r in trials),
                "runs": len(trials),
            }
        rust, python = row["rust"], row["python"]
        row["lead"] = "Awaiting both backends"
        if rust and python:
            if rust["errors"] or python["errors"]:
                row["lead"] = "Errors — inspect trials"
            elif min(rust["rate"], python["rate"]) <= 0:
                row["lead"] = "Insufficient successful requests"
            elif rust["rate"] == python["rate"]:
                row["lead"] = "Equal"
            else:
                winner, loser, label = (
                    (rust, python, "Rust")
                    if rust["rate"] > python["rate"]
                    else (python, rust, "Python")
                )
                row["lead"] = f"{label} +{(winner['rate'] / loser['rate'] - 1) * 100:.1f}%"
        rows.append(row)
    return rows


def run_state(data):
    config = data.get("configuration", {})
    target_names = [pair.split("=", 1)[0] for pair in config.get("targets", "").split(",") if pair]
    expected = {
        (target, repeat, workload, concurrency)
        for target in target_names
        for repeat in range(1, int(config.get("repeats", 0)) + 1)
        for workload in WORKLOADS
        for concurrency in config.get("concurrency", [])
    }
    trials = data.get("results", [])
    seen = {(r["target"], r["repeat"], r["workload"], r["concurrency"]) for r in trials}
    errors = sum(number(r["errors"]) for r in trials)
    capped = any(r.get("sampleLimitReached") for r in trials)
    complete = bool(expected) and expected == seen and len(trials) == len(expected)
    status = data.get("status")
    if status == "failed" or errors or capped:
        label = "FAILED / CHECK ERRORS"
    elif status == "running":
        label = "RUNNING"
    elif not complete:
        label = "INCOMPLETE"
    else:
        label = "COMPLETE"
    return label, len(trials), len(expected), errors


def notes(data):
    text = [
        "Throughput = successful requests divided by total measured time across repeats. Higher is better.",
        "p95 is the median of the individual runs' p95 values, not a pooled percentile. Lower is better.",
        "The observed lead describes this run; it is not a statistical significance test or a language-wide speed claim.",
        "Targets run sequentially on shared hardware. CPU limits are ceilings, not dedicated cores.",
    ]
    cpus = [r.get("clientCpuPercentOfOneCore") for r in data.get("results", [])]
    cpus = [number(value) for value in cpus if value is not None]
    if cpus:
        text.append(
            f"Peak load-generator CPU use: {max(cpus):.1f}% of one core. This rig has one Python process."
        )
        if max(cpus) >= 85:
            text.append(
                "The load generator approached one full core. Client overhead may limit the measured throughput; this does not establish backend capacity."
            )
    else:
        text.append(
            "This older run did not measure load-generator CPU use, so client saturation cannot be ruled out."
        )
    label, done, expected, _ = run_state(data)
    if label != "COMPLETE":
        text.append(
            f"Run is {label.lower()}: {done}/{expected} expected trials. Do not use a partial run to declare a winner."
        )
    if data.get("failure"):
        text.append("Failure: " + str(data["failure"]))
    return text


def fmt(value, digits=1):
    return "—" if value is None else f"{value:,.{digits}f}"


def markdown(data):
    state, done, expected, errors = run_state(data)
    total = sum(r["requests"] for r in data.get("results", []))
    output = [
        "# Sat-Tel — backend throughput",
        "",
        f"**{state}** · {done}/{expected} trials · {total:,} requests · {errors:,} errors",
        "",
        str(data.get("deployment", "Deployment not recorded")),
        "",
        f"Run started: {data.get('timestamp', 'not recorded')}",
        "",
        "| Workload | Clients | Rust req/s | Python req/s | Observed lead | Median run p95 ms, Rust / Python | Errors, Rust / Python |",
        "| --- | ---: | ---: | ---: | --- | ---: | ---: |",
    ]
    for row in summarize(data):
        r, p = row["rust"], row["python"]
        label = WORKLOADS.get(row["workload"], row["workload"]).replace("|", "\\|")
        output.append(
            f"| {label} | {row['clients']} | {fmt(r['rate'] if r else None)} | {fmt(p['rate'] if p else None)} | {row['lead']} | "
            f"{fmt(r['p95'] if r else None)} / {fmt(p['p95'] if p else None)} | {r['errors'] if r else '—'} / {p['errors'] if p else '—'} |"
        )
    output.extend(["", *["- " + note for note in notes(data)], ""])
    return "\n".join(output)


def terminal(data):
    state, done, expected, errors = run_state(data)
    lines = [
        "",
        f"Sat-Tel throughput — {state}",
        str(data.get("deployment", "")),
        f"Trials: {done}/{expected}    Requests: {sum(r['requests'] for r in data.get('results', [])):,}    Errors: {errors:,}",
        "",
        f"{'Workload':<26} {'Clients':>7} {'Rust req/s':>12} {'Python req/s':>13}  {'Observed lead':<18}  {'p95 ms R/P':>15}",
    ]
    for row in summarize(data):
        r, p = row["rust"], row["python"]
        latency = f"{fmt(r['p95'] if r else None)}/{fmt(p['p95'] if p else None)}"
        lines.append(
            f"{WORKLOADS.get(row['workload'], row['workload']):<26} {row['clients']:>7} {fmt(r['rate'] if r else None):>12} {fmt(p['rate'] if p else None):>13}  {row['lead']:<18}  {latency:>15}"
        )
    lines.extend(["", *notes(data)])
    return "\n".join(lines)


def render_html(data):
    def escape(value):
        return html.escape(str(value), quote=True)

    state, done, expected, errors = run_state(data)
    body = []
    for row in summarize(data):
        cells = [
            f"<th scope='row'>{escape(WORKLOADS.get(row['workload'], row['workload']))}</th>",
            f"<td>{escape(row['clients'])}</td>",
        ]
        for target in ("rust", "python"):
            item = row[target]
            cells.append(
                "<td>—</td>"
                if item is None
                else f"<td class='{target}'><strong>{fmt(item['rate'])}</strong><small>{fmt(item['low'])}–{fmt(item['high'])} across {item['runs']} runs</small></td>"
            )
        r, p = row["rust"], row["python"]
        cells.extend(
            [
                f"<td>{escape(row['lead'])}</td>",
                f"<td>{fmt(r['p95'] if r else None)} / {fmt(p['p95'] if p else None)}</td>",
                f"<td>{r['errors'] if r else '—'} / {p['errors'] if p else '—'}</td>",
            ]
        )
        body.append("<tr>" + "".join(cells) + "</tr>")
    note_html = "".join(f"<li>{escape(note)}</li>" for note in notes(data))
    rows_html = "".join(body)
    total = sum(r["requests"] for r in data.get("results", []))
    return f"""<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Sat-Tel | Backend throughput</title>
<style>
:root{{color-scheme:dark;font:16px/1.5 system-ui,sans-serif;background:#0c131e;color:#e2eaf3}}
body{{max-width:1350px;margin:auto;padding:32px 24px}}header{{border-bottom:1px solid #304055;padding-bottom:24px}}
.brand{{letter-spacing:.2em;color:#9ab1c8;font-size:13px;font-weight:700}}h1{{font-size:clamp(28px,4vw,46px);margin:12px 0}}
.stats{{display:flex;gap:16px;flex-wrap:wrap;margin:24px 0}}.stat{{border:1px solid #304055;border-radius:8px;padding:16px 24px;min-width:140px;background:#121d2c}}
.stat strong{{display:block;font-size:26px}}.stat span,small{{color:#a7b8ca}}.status{{font-weight:700;color:{"#75e2b7" if state == "COMPLETE" else "#ffd081"}}}
.table-wrap{{overflow-x:auto;border:1px solid #304055;border-radius:8px}}table{{width:100%;border-collapse:collapse;white-space:nowrap;background:#111c2a}}
th,td{{padding:17px 16px;text-align:right;border-bottom:1px solid #253347;font-variant-numeric:tabular-nums}}th:first-child{{text-align:left}}
thead{{font-size:12px;letter-spacing:.03em;background:#172437}}tbody th{{font-weight:500}}td strong{{font-size:22px}}
small{{display:block;font-size:11px;margin-top:3px}}.rust strong{{color:#ffbf87}}.python strong{{color:#7ed8fa}}
.notes{{margin-top:28px;max-width:1000px;color:#bccbd9}}li{{margin:10px 0}}.meta{{color:#a7b8ca;max-width:1100px}}
@media print{{:root{{color-scheme:light;color:#111;background:white}}body{{padding:0}}table,.stat,thead{{background:white}}.meta,.notes,small{{color:#333}}}}
</style>
<header><div class="brand">SAT-TEL / BENCHMARKS</div><h1>Backend throughput</h1>
<div class="status">{escape(state)}</div><p class="meta">{escape(data.get("deployment", "Deployment not recorded"))}</p>
<small>Run started: {escape(data.get("timestamp", "not recorded"))}</small></header>
<div class="stats"><div class="stat"><strong>{total:,}</strong><span>HTTP requests</span></div><div class="stat"><strong>{errors:,}</strong><span>Errors</span></div><div class="stat"><strong>{done} / {expected}</strong><span>Trials recorded</span></div></div>
<div class="table-wrap"><table><thead><tr><th>WORKLOAD</th><th>CLIENTS</th><th>RUST REQ/S</th><th>PYTHON REQ/S</th><th>OBSERVED LEAD</th><th>MEDIAN RUN P95 MS<br>RUST / PYTHON</th><th>ERRORS<br>RUST / PYTHON</th></tr></thead><tbody>{rows_html}</tbody></table></div>
<section class="notes"><h2>How to read this</h2><ul>{note_html}</ul></section></html>"""


def save_reports(data, destination):
    destination = Path(destination)
    destination.parent.mkdir(parents=True, exist_ok=True)
    for suffix, content in [
        (".json", json.dumps(data, indent=2) + "\n"),
        (".md", markdown(data)),
        (".html", render_html(data)),
    ]:
        path = destination.with_suffix(suffix)
        temporary = path.with_name(path.name + ".tmp")
        temporary.write_text(content, encoding="utf-8")
        temporary.replace(path)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    data = json.loads(args.file.read_text())
    print(terminal(data))
    if args.output:
        save_reports(data, args.output)
