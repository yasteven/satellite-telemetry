use crate::{Result, cli::Config};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Row {
    pub target: String,
    pub workload: String,
    pub connections: usize,
    pub repeat: usize,
    pub started_unix: f64,
    pub seconds: f64,
    pub requests: u64,
    pub successes: u64,
    pub errors: u64,
    pub rps: f64,
    pub transactions: u64,
    pub payload_bytes: u64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub client_cpu_cores: f64,
    pub client_peak_thread_percent: f64,
    pub reconnects: u64,
    pub status_counts: BTreeMap<String, u64>,
    pub failures: Vec<String>,
}
#[derive(Serialize)]
pub struct Report {
    pub status: String,
    pub expected: usize,
    pub threads: usize,
    pub targets: Vec<(String, String)>,
    pub connections: Vec<usize>,
    pub repeats: usize,
    pub seconds: f64,
    pub warmup: f64,
    pub entries: usize,
    pub workloads: Vec<String>,
    pub rows: Vec<Row>,
    pub notes: Vec<String>,
    pub tester_os: String,
    pub tester_arch: String,
}
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    match values.len() {
        0 => 0.,
        n if n % 2 == 1 => values[n / 2],
        n => (values[n / 2 - 1] + values[n / 2]) / 2.,
    }
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
impl Report {
    pub fn new(c: &Config) -> Self {
        Self {
            status: "RUNNING".into(),
            expected: c.targets.len() * c.workloads.len() * c.connections.len() * c.repeats,
            threads: c.threads,
            targets: c.targets.clone(),
            connections: c.connections.clone(),
            repeats: c.repeats,
            seconds: c.seconds.as_secs_f64(),
            warmup: c.warmup.as_secs_f64(),
            entries: c.entries,
            workloads: c.workloads.clone(),
            rows: vec![],
            notes: vec![],
            tester_os: std::env::consts::OS.into(),
            tester_arch: std::env::consts::ARCH.into(),
        }
    }
    pub fn text(&self) -> String {
        let mut out = format!(
            "Sat-Tel LAN comparison — {}\nTrials: {}/{} | Requests: {} | Errors: {} | Tester: {} {} / {} native threads\n\n",
            self.status,
            self.rows.len(),
            self.expected,
            self.rows.iter().map(|r| r.requests).sum::<u64>(),
            self.rows.iter().map(|r| r.errors).sum::<u64>(),
            self.tester_os,
            self.tester_arch,
            self.threads
        );
        writeln!(
            out,
            "{:<24} {:<5} {:>5} {:>11} {:>11} {:>10} {:>10} {:>8} {:>7}",
            "Backend",
            "Work",
            "Conns",
            "Req/sec",
            "CRUD/sec",
            "p95 ms*",
            "p99 ms*",
            "CPU cores",
            "Errors"
        )
        .unwrap();
        for workload in &self.workloads {
            for &connections in &self.connections {
                let mut rates = Vec::new();
                let mut complete = self.status == "COMPLETE";
                for (label, _) in &self.targets {
                    let rows = self
                        .rows
                        .iter()
                        .filter(|r| {
                            &r.target == label
                                && &r.workload == workload
                                && r.connections == connections
                        })
                        .collect::<Vec<_>>();
                    if rows.is_empty() {
                        complete = false;
                        continue;
                    }
                    let elapsed = rows.iter().map(|r| r.seconds).sum::<f64>();
                    let rate = rows.iter().map(|r| r.successes).sum::<u64>() as f64 / elapsed;
                    let errors = rows.iter().map(|r| r.errors).sum::<u64>();
                    let transactions =
                        rows.iter().map(|r| r.transactions).sum::<u64>() as f64 / elapsed;
                    let p95 = median(rows.iter().map(|r| r.p95_ms).collect());
                    let p99 = median(rows.iter().map(|r| r.p99_ms).collect());
                    let cpu = rows
                        .iter()
                        .map(|r| r.client_cpu_cores * r.seconds)
                        .sum::<f64>()
                        / elapsed;
                    writeln!(out,"{label:<24} {workload:<5} {connections:>5} {rate:>11.1} {transactions:>11.1} {p95:>10.3} {p99:>10.3} {cpu:>8.2} {errors:>7}").unwrap();
                    rates.push((label, rate));
                    complete &= rows.len() == self.repeats && errors == 0;
                }
                if rates.len() == 2 && complete && rates.iter().all(|(_, r)| *r > 0.) {
                    let (winner, loser) = if rates[0].1 >= rates[1].1 {
                        (rates[0], rates[1])
                    } else {
                        (rates[1], rates[0])
                    };
                    writeln!(
                        out,
                        "  Observed throughput: {} +{:.1}% over {} at {connections} connections",
                        winner.0,
                        (winner.1 / loser.1 - 1.) * 100.,
                        loser.0
                    )
                    .unwrap();
                }
            }
        }
        out.push_str("\nReq/sec = successful HTTP requests / actual elapsed time, including final in-flight drain.\nCRUD/sec = completed POST + GET + DELETE transactions; each normally uses 3 HTTP requests.\n*p95/p99 = median of each trial's percentile, not a pooled percentile.\nSetup/warmup excluded; same seeded data and work per target; sequential targets with alternating order.\nClosed-loop concurrency test: latencies describe this load, not fixed-arrival-rate production traffic.\nCPU cores = tester process CPU seconds / wall seconds (1.0 means one fully busy CPU).\n");
        if self.rows.iter().any(|r| {
            r.client_peak_thread_percent >= 90. || r.client_cpu_cores >= self.threads as f64 * 0.85
        }) {
            out.push_str("CAUTION: tester CPU approached saturation in at least one trial. This may limit throughput.\n");
        }
        out.push_str("A throughput plateau can also be the server or LAN. Check host CPU/throttling and network bandwidth.\nThe host helper allows 4 CPU per backend; Rust has 4 workers, Python retains 1 worker and one shared store.\n");
        for note in &self.notes {
            writeln!(out, "NOTE: {note}").unwrap();
        }
        for row in &self.rows {
            for failure in &row.failures {
                writeln!(out, "FAILURE {} / {}: {failure}", row.target, row.workload).unwrap();
            }
        }
        out
    }
    fn html(&self) -> String {
        let mut out = String::from(
            "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Sat-Tel LAN throughput</title><style>body{font:15px system-ui;background:#101820;color:#e5edf3;margin:32px}h1{font-size:26px}pre{font:13px/1.6 ui-monospace,monospace;overflow:auto;padding:20px;background:#172630;border-radius:8px}table{border-collapse:collapse;white-space:nowrap}td,th{text-align:right;padding:9px 12px;border-bottom:1px solid #344854}th{color:#88deca}td:first-child,th:first-child{text-align:left}.scroll{overflow:auto}p{max-width:90ch;line-height:1.6}</style><h1>Sat-Tel / LAN throughput</h1><p>Native Rust request source. Persistent HTTP/1.1 connections. Each target is tested sequentially.</p>",
        );
        for (label, url) in &self.targets {
            write!(out, "<p><b>{}</b>: {}</p>", escape(label), escape(url)).unwrap();
        }
        write!(out,"<pre>{}</pre><h2>Individual trials</h2><p>Payload Mbit/s counts response bodies only; HTTP, TCP and Ethernet overhead are additional. Compare this with your LAN link speed. Peak thread CPU is sampled on Linux. Reconnects count new sockets after warmup.</p><div class=\"scroll\"><table><tr><th>Backend</th><th>Work</th><th>Conns</th><th>Run</th><th>Req/sec</th><th>p50 ms</th><th>p95 ms</th><th>p99 ms</th><th>Errors</th><th>Tester cores</th><th>Peak thread %</th><th>Payload Mbit/s</th><th>Reconnects</th></tr>",escape(&self.text())).unwrap();
        for r in &self.rows {
            write!(out,"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.1}</td><td>{:.3}</td><td>{:.3}</td><td>{:.3}</td><td>{}</td><td>{:.2}</td><td>{:.1}</td><td>{:.2}</td><td>{}</td></tr>",escape(&r.target),escape(&r.workload),r.connections,r.repeat,r.rps,r.p50_ms,r.p95_ms,r.p99_ms,r.errors,r.client_cpu_cores,r.client_peak_thread_percent,r.payload_bytes as f64*8./r.seconds/1e6,r.reconnects).unwrap();
        }
        out.push_str("</table></div></html>");
        out
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        fs::create_dir_all(path)?;
        let mut csv = String::from(
            "target,workload,connections,repeat,start_unix,elapsed_seconds,requests,successes,errors,requests_per_second,crud_per_second,p50_ms,p95_ms,p99_ms,max_ms,tester_cpu_cores,tester_peak_thread_percent,response_payload_mbit_s,reconnects\n",
        );
        for r in &self.rows {
            writeln!(
                csv,
                "{},{},{},{},{:.6},{:.6},{},{},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{}",
                r.target,
                r.workload,
                r.connections,
                r.repeat,
                r.started_unix,
                r.seconds,
                r.requests,
                r.successes,
                r.errors,
                r.rps,
                r.transactions as f64 / r.seconds,
                r.p50_ms,
                r.p95_ms,
                r.p99_ms,
                r.max_ms,
                r.client_cpu_cores,
                r.client_peak_thread_percent,
                r.payload_bytes as f64 * 8. / r.seconds / 1e6,
                r.reconnects
            )?;
        }
        for (name, body) in [
            ("report.txt", self.text()),
            ("report.html", self.html()),
            ("trials.csv", csv),
            ("report.json", serde_json::to_string_pretty(self)?),
        ] {
            let tmp = path.join(format!(".{name}.tmp"));
            fs::write(&tmp, body)?;
            fs::rename(tmp, path.join(name))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn median_and_html_escaping() {
        assert_eq!(median(vec![4., 2., 9., 1.]), 3.);
        assert_eq!(escape("<script>&\""), "&lt;script&gt;&amp;&quot;");
    }
    #[test]
    fn incomplete_report_has_no_winner() {
        let config = Config::parse(&["--host".into(), "127.0.0.1".into()]).unwrap();
        let report = Report::new(&config);
        assert!(!report.text().contains("Observed throughput:"));
    }
    #[test]
    fn rates_use_total_work_over_total_time_and_escape_failure_text() {
        let config = Config::parse(&[
            "--host".into(),
            "localhost".into(),
            "--connections".into(),
            "8".into(),
            "--repeats".into(),
            "2".into(),
            "--workloads".into(),
            "get".into(),
        ])
        .unwrap();
        let mut report = Report::new(&config);
        let row: Row = serde_json::from_value(serde_json::json!({
            "target":"rust","workload":"get","connections":8,"repeat":1,
            "started_unix":0.,"seconds":1.,"requests":100,"successes":100,"errors":0,
            "rps":100.,"transactions":0,"payload_bytes":1000,"p50_ms":1.,"p95_ms":2.,
            "p99_ms":3.,"max_ms":4.,"client_cpu_cores":1.,"client_peak_thread_percent":20.,
            "reconnects":0,"status_counts":{"200":100},"failures":[]
        }))
        .unwrap();
        let mut second = row.clone();
        second.repeat = 2;
        second.seconds = 3.;
        second.rps = 100. / 3.;
        report.rows = vec![row, second];
        let text = report.text();
        let line = text.lines().find(|s| s.starts_with("rust ")).unwrap();
        assert_eq!(line.split_whitespace().nth(3), Some("50.0"));
        report.notes.push("<script>alert('x')</script>".into());
        assert!(!report.html().contains("<script>"));
    }
}
