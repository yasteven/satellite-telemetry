use crate::{
    Result,
    cli::Config,
    http::{Connection, Target},
    report::{Report, Row},
};
use bytes::Bytes;
use hdrhistogram::Histogram;
use hyper::Method;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{sync::watch, task::JoinSet};

#[derive(Clone)]
struct Dataset {
    prefix: String,
    baseline: Option<usize>,
    ids: Vec<String>,
    reads: Vec<String>,
    lists: Vec<String>,
    write: Bytes,
}
fn body(name: &str, n: usize) -> Bytes {
    Bytes::from(serde_json::to_vec(&json!({"satelliteId":name,"timestamp":"2026-12-04T20:00:00Z","altitude":400+n,"velocity":7.+n as f64/1000.,"status":"healthy"})).unwrap())
}
fn id(reply: &[u8]) -> Result<String> {
    let v: Value = serde_json::from_slice(reply)?;
    let s = v
        .get("id")
        .and_then(Value::as_str)
        .ok_or("POST response missing id")?;
    // Reject path/control characters before using a returned ID in a URI.
    if s.len() != 36 || !s.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return Err("POST returned an invalid UUID".into());
    }
    Ok(s.into())
}
async fn cleanup(
    target: &Target,
    prefix: &str,
    timeout: Duration,
    writes_only: bool,
) -> Result<()> {
    let mut c = Connection::open(target, timeout).await?;
    let suffixes = if writes_only {
        vec!["write".to_string()]
    } else {
        (0..10)
            .map(|n| n.to_string())
            .chain(std::iter::once("write".into()))
            .collect()
    };
    for suffix in suffixes {
        loop {
            let path = format!("/telemetry?satelliteId={prefix}{suffix}&limit=1000");
            let r = c.checked(Method::GET, &path, Bytes::new(), 200).await?;
            let entries: Vec<Value> = serde_json::from_slice(&r.body)?;
            if entries.is_empty() {
                break;
            }
            for entry in entries {
                if entry["satelliteId"].as_str() != Some(&format!("{prefix}{suffix}")) {
                    return Err(
                        "Cleanup refused: server returned an entry belonging to another dataset"
                            .into(),
                    );
                }
                let s = id(&serde_json::to_vec(&entry)?)?;
                c.checked(
                    Method::DELETE,
                    &format!("/telemetry/{s}"),
                    Bytes::new(),
                    204,
                )
                .await?;
            }
        }
    }
    Ok(())
}

async fn seed(target: &Target, prefix: String, config: &Config) -> Result<Dataset> {
    let mut c = Connection::open(target, config.timeout).await?;
    c.checked(Method::GET, "/health", Bytes::new(), 200).await?;
    let baseline = c
        .checked(Method::GET, "/telemetry?limit=1", Bytes::new(), 200)
        .await?;
    println!(
        "{}: connected to {}; existing rows: {}",
        target.label,
        target.url,
        baseline.total.map_or("unknown".into(), |n| n.to_string())
    );
    // Exercise write/read/delete before throughput timing. This also catches
    // multiple independent Python stores hidden behind a load balancer.
    let test_body = body(&format!("{prefix}write"), 0);
    let created = c
        .checked(Method::POST, "/telemetry", test_body.clone(), 201)
        .await?;
    let test_id = id(&created.body)?;
    let path = format!("/telemetry/{test_id}");
    for _ in 0..8 {
        let mut verify = Connection::open(target, config.timeout).await?;
        let read = verify
            .checked(Method::GET, &path, Bytes::new(), 200)
            .await?;
        let data: Value = serde_json::from_slice(&read.body)?;
        let expected: Value = serde_json::from_slice(&test_body)?;
        for field in ["satelliteId", "timestamp", "altitude", "velocity", "status"] {
            // The two backends can serialize normalized timestamps differently.
            if field != "timestamp"
                && if matches!(field, "altitude" | "velocity") {
                    data[field].as_f64() != expected[field].as_f64()
                } else {
                    data[field] != expected[field]
                }
            {
                return Err(format!("Preflight: {field} did not round-trip").into());
            }
        }
    }
    c.checked(Method::DELETE, &path, Bytes::new(), 204).await?;
    c.checked(Method::GET, &path, Bytes::new(), 404).await?;
    let mut ids = Vec::new();
    for n in 0..config.entries {
        let r = c
            .checked(
                Method::POST,
                "/telemetry",
                body(&format!("{prefix}{}", n % 10), n),
                201,
            )
            .await?;
        ids.push(id(&r.body)?);
    }
    let lists=(0..10).map(|n|format!("/telemetry?satelliteId={prefix}{n}&status=healthy&limit=20&offset=0&sortBy=altitude&order=desc")).collect::<Vec<_>>();
    for (n, path) in lists.iter().enumerate() {
        let r = c.checked(Method::GET, path, Bytes::new(), 200).await?;
        let entries: Vec<Value> = serde_json::from_slice(&r.body)?;
        let expected = ((config.entries + 9 - n) / 10).min(20);
        if entries.len() != expected
            || entries
                .iter()
                .any(|v| v["satelliteId"] != format!("{prefix}{n}") || v["status"] != "healthy")
            || entries
                .windows(2)
                .any(|w| w[0]["altitude"].as_f64() < w[1]["altitude"].as_f64())
        {
            return Err("Preflight failed: filtered/paginated/sorted list is incorrect".into());
        }
    }
    let reads = ids.iter().map(|id| format!("/telemetry/{id}")).collect();
    Ok(Dataset {
        prefix: prefix.clone(),
        baseline: baseline.total,
        ids,
        reads,
        lists,
        write: body(&format!("{prefix}write"), 0),
    })
}

struct Stats {
    requests: u64,
    successes: u64,
    transactions: u64,
    bytes: u64,
    histogram: Histogram<u64>,
    status: BTreeMap<String, u64>,
    failures: Vec<String>,
}
impl Stats {
    fn new() -> Self {
        Self {
            requests: 0,
            successes: 0,
            transactions: 0,
            bytes: 0,
            histogram: Histogram::new(3).unwrap(),
            status: BTreeMap::new(),
            failures: vec![],
        }
    }
    fn failure(&mut self, s: String) {
        if self.failures.len() < 5 {
            self.failures.push(s);
        }
    }
    fn merge(&mut self, s: Self) {
        self.requests += s.requests;
        self.successes += s.successes;
        self.transactions += s.transactions;
        self.bytes += s.bytes;
        self.histogram.add(s.histogram).unwrap();
        for (k, v) in s.status {
            *self.status.entry(k).or_default() += v;
        }
        for s in s.failures {
            self.failure(s);
        }
    }
    async fn issue(
        &mut self,
        c: &mut Connection,
        method: Method,
        path: &str,
        body: Bytes,
        expected: u16,
    ) -> Option<Bytes> {
        let start = Instant::now();
        let reply = c.request(method.clone(), path, body).await;
        self.requests += 1;
        self.histogram
            .record((start.elapsed().as_micros() as u64).max(1))
            .unwrap();
        match reply {
            Ok(reply) => {
                self.bytes += reply.body.len() as u64;
                *self.status.entry(reply.status.to_string()).or_default() += 1;
                if reply.status == expected {
                    self.successes += 1;
                    Some(reply.body)
                } else {
                    self.failure(format!(
                        "{method} {path}: expected {expected}, got {}",
                        reply.status
                    ));
                    None
                }
            }
            Err(error) => {
                *self.status.entry("transport".into()).or_default() += 1;
                self.failure(format!("{method} {path}: {error}"));
                None
            }
        }
    }
}

async fn load(
    mut c: Connection,
    data: Arc<Dataset>,
    workload: String,
    index: usize,
    start: Instant,
    duration: Duration,
    stop: Arc<AtomicBool>,
) -> (Connection, Stats) {
    let mut s = Stats::new();
    let mut turn = index;
    let deadline = start + duration;
    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
        match workload.as_str() {
            "get" => {
                s.issue(
                    &mut c,
                    Method::GET,
                    &data.reads[turn % data.ids.len()],
                    Bytes::new(),
                    200,
                )
                .await;
            }
            "list" => {
                s.issue(
                    &mut c,
                    Method::GET,
                    &data.lists[turn % 10],
                    Bytes::new(),
                    200,
                )
                .await;
            }
            _ => {
                if let Some(created) = s
                    .issue(&mut c, Method::POST, "/telemetry", data.write.clone(), 201)
                    .await
                {
                    match id(&created) {
                        Ok(id) => {
                            let path = format!("/telemetry/{id}");
                            let read = s
                                .issue(&mut c, Method::GET, &path, Bytes::new(), 200)
                                .await
                                .is_some();
                            // Finish each started transaction, including its DELETE,
                            // even when the measurement deadline/Ctrl-C arrives.
                            let deleted = s
                                .issue(&mut c, Method::DELETE, &path, Bytes::new(), 204)
                                .await
                                .is_some();
                            if read && deleted {
                                s.transactions += 1;
                            }
                        }
                        Err(error) => {
                            s.successes -= 1;
                            s.failure(error.to_string());
                        }
                    }
                }
            }
        }
        turn = turn.wrapping_add(1);
    }
    (c, s)
}

struct Cpu {
    process: f64,
    threads: BTreeMap<String, f64>,
}
impl Cpu {
    fn snapshot() -> Self {
        let process = {
            let mut t = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // POSIX process CPU clock includes all native runtime worker threads.
            let rc = unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) };
            if rc == 0 {
                t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
            } else {
                0.
            }
        };
        let mut threads = BTreeMap::new();
        #[cfg(target_os = "linux")]
        if let Ok(tasks) = std::fs::read_dir("/proc/self/task") {
            let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
            if hz > 0. {
                for task in tasks.flatten() {
                    if let Ok(stat) = std::fs::read_to_string(task.path().join("stat")) {
                        if let Some((_, rest)) = stat.rsplit_once(')') {
                            let f = rest.split_whitespace().collect::<Vec<_>>();
                            if let (Some(u), Some(s)) = (
                                f.get(11).and_then(|v| v.parse::<f64>().ok()),
                                f.get(12).and_then(|v| v.parse::<f64>().ok()),
                            ) {
                                threads.insert(
                                    task.file_name().to_string_lossy().into_owned(),
                                    (u + s) / hz,
                                );
                            }
                        }
                    }
                }
            }
        }
        Self { process, threads }
    }
}

async fn phase(
    connections: Vec<Connection>,
    data: Arc<Dataset>,
    workload: &str,
    duration: Duration,
    stop: Arc<AtomicBool>,
) -> Result<(Vec<Connection>, Stats, f64, f64, f64, Instant)> {
    let (tx, rx) = watch::channel(None::<Instant>);
    let mut jobs = JoinSet::new();
    for (index, c) in connections.into_iter().enumerate() {
        let mut rx = rx.clone();
        let data = data.clone();
        let workload = workload.to_owned();
        let stop = stop.clone();
        jobs.spawn(async move {
            rx.changed().await.expect("trial start signal");
            let start = (*rx.borrow()).expect("trial start");
            load(c, data, workload, index, start, duration, stop).await
        });
    }
    let before = Cpu::snapshot();
    let start = Instant::now();
    tx.send(Some(start))?;
    let mut returned = Vec::new();
    // Do not merge histograms or print while requests are still being measured.
    while let Some(result) = jobs.join_next().await {
        returned.push(result?);
    }
    let ended = Instant::now();
    let elapsed = ended.duration_since(start).as_secs_f64();
    let after = Cpu::snapshot();
    let peak = after
        .threads
        .iter()
        .filter_map(|(k, v)| before.threads.get(k).map(|old| (v - old) / elapsed * 100.))
        .fold(0., f64::max);
    let mut connections = Vec::new();
    let mut stats = Stats::new();
    for (c, s) in returned {
        connections.push(c);
        stats.merge(s);
    }
    Ok((
        connections,
        stats,
        elapsed,
        (after.process - before.process) / elapsed,
        peak,
        ended,
    ))
}

async fn trial(
    target: &Target,
    data: Arc<Dataset>,
    workload: &str,
    clients: usize,
    repeat: usize,
    config: &Config,
    stop: Arc<AtomicBool>,
) -> Result<Row> {
    let mut tasks = JoinSet::new();
    for _ in 0..clients {
        let target = target.clone();
        let timeout = config.timeout;
        tasks.spawn(async move { Connection::open(&target, timeout).await });
    }
    let mut connections = Vec::new();
    while let Some(result) = tasks.join_next().await {
        connections.push(result??);
    }
    let (connections, warmup, ..) = phase(
        connections,
        data.clone(),
        workload,
        config.warmup,
        stop.clone(),
    )
    .await?;
    if warmup.requests != warmup.successes {
        return Err(format!("{} warmup failed: {:?}", target.label, warmup.failures).into());
    }
    let connect_before: u64 = connections.iter().map(|c| c.connects).sum();
    let started_unix = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
    let (connections, s, elapsed, cpu, peak, _) =
        phase(connections, data, workload, config.seconds, stop).await?;
    let reconnects = connections.iter().map(|c| c.connects).sum::<u64>() - connect_before;
    Ok(Row {
        target: target.label.clone(),
        workload: workload.into(),
        connections: clients,
        repeat,
        started_unix,
        seconds: elapsed,
        requests: s.requests,
        successes: s.successes,
        errors: s.requests - s.successes,
        rps: s.successes as f64 / elapsed,
        transactions: s.transactions,
        payload_bytes: s.bytes,
        p50_ms: s.histogram.value_at_quantile(0.50) as f64 / 1000.,
        p95_ms: s.histogram.value_at_quantile(0.95) as f64 / 1000.,
        p99_ms: s.histogram.value_at_quantile(0.99) as f64 / 1000.,
        max_ms: s.histogram.max() as f64 / 1000.,
        client_cpu_cores: cpu,
        client_peak_thread_percent: peak,
        reconnects,
        status_counts: s.status,
        failures: s.failures,
    })
}

pub async fn run(config: Config, stop: Arc<AtomicBool>) -> Result<bool> {
    let mut report = Report::new(&config);
    report.save(&config.output)?;
    let mut datasets: Vec<(Target, Arc<Dataset>)> = Vec::new();
    let prefix = format!(
        "BENCHN-{:x}-{}-",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        std::process::id()
    );
    println!(
        "Sat-Tel native LAN test | {} worker threads | {} entries per target",
        config.threads, config.entries
    );
    println!(
        "Persistent HTTP/1.1; targets sequential; setup and warmup excluded. Ctrl-C saves partial results."
    );
    let result:Result<()>=async {
        // Resolve all targets before modifying either. Setup/cleanup is outside timing.
        let mut targets=Vec::new();
        for (label,url) in &config.targets { targets.push(Target::resolve(label,url).await?); }
        for target in targets {
            match seed(&target,prefix.clone(),&config).await {
                Ok(data)=>datasets.push((target,Arc::new(data))),
                Err(error)=>{
                    if let Err(clean)=cleanup(&target,&prefix,config.timeout,false).await {report.notes.push(format!("{} cleanup failed: {clean}; dataset prefix {prefix}",target.label));}
                    return Err(error);
                }
            }
            if stop.load(Ordering::Relaxed) {return Ok(());}
        }
        if datasets.len() > 1 {
            let baseline = datasets[0].1.baseline;
            if baseline.is_none() || datasets.iter().any(|(_, data)| data.baseline != baseline) {
                return Err("Cannot compare list workloads with unknown or unequal starting row counts. Use the two dedicated empty benchmark containers.".into());
            }
        }
        for repeat in 1..=config.repeats {
            for workload in &config.workloads {
                for &clients in &config.connections {
                    let indices:Vec<_>=if repeat%2==1 {(0..datasets.len()).collect()} else {(0..datasets.len()).rev().collect()};
                    for index in indices {
                        if stop.load(Ordering::Relaxed) {return Ok(());}
                        let (target,data)=&datasets[index];
                        println!("{} | {workload} | {clients} connections | repeat {repeat}/{}: warming up...",target.label,config.repeats);
                        let row=trial(target,data.clone(),workload,clients,repeat,&config,stop.clone()).await?;
                        println!("  {:>10.1} req/s | p50 {:7.3} ms | p95 {:7.3} ms | p99 {:7.3} ms | {} errors | tester {:.2} cores | busiest thread {:.0}%",row.rps,row.p50_ms,row.p95_ms,row.p99_ms,row.errors,row.client_cpu_cores,row.client_peak_thread_percent);
                        let failed=row.errors>0 || row.requests==0;
                        report.rows.push(row);
                        report.save(&config.output)?;
                        if workload=="crud" {cleanup(target,&data.prefix,config.timeout,true).await?;}
                        if failed {return Err("Trial failed; stopping to preserve comparable datasets. See failure examples in report.".into());}
                    }
                }
            }
        }
        Ok(())
    }.await;
    for (target, data) in &datasets {
        if let Err(error) = cleanup(target, &data.prefix, config.timeout, false).await {
            report.notes.push(format!(
                "{} cleanup failed: {error}; dataset prefix {}",
                target.label, data.prefix
            ));
        }
    }
    report.status = if result.is_err() {
        "FAILED"
    } else if stop.load(Ordering::Relaxed) || report.rows.len() != report.expected {
        "INCOMPLETE"
    } else {
        "COMPLETE"
    }
    .into();
    if let Err(error) = result {
        report.notes.push(error.to_string());
    }
    if !report.notes.is_empty() && report.status == "COMPLETE" {
        report.status = "FAILED".into();
    }
    report.save(&config.output)?;
    println!("\n{}", report.text());
    println!(
        "HTML report: {}",
        config.output.join("report.html").display()
    );
    println!(
        "CSV details: {}",
        config.output.join("trials.csv").display()
    );
    Ok(report.status == "COMPLETE")
}
