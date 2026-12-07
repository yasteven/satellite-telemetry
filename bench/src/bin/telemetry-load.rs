//! Populate the real HTTP store from a native LAN client; retain rows for viewer tests.
use bytes::Bytes;
use hyper::Method;
use sat_tel_bench::{
    Result,
    http::{Connection, Target},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{sync::mpsc, task::JoinSet};

#[derive(Clone, Serialize, Deserialize)]
struct Manifest {
    version: u8,
    target: String,
    prefix: String,
    satellites: usize,
    requested: usize,
}
struct Config {
    targets: Vec<(String, String)>,
    count: usize,
    satellites: usize,
    threads: usize,
    connections: usize,
    output: PathBuf,
    cleanup: Option<PathBuf>,
}
fn parse(args: Vec<String>) -> Result<Config> {
    let mut c = Config {
        targets: vec![],
        count: 1000,
        satellites: 100,
        threads: 12,
        connections: 32,
        output: "results/viewer".into(),
        cleanup: None,
    };
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("{flag} needs a value; use --help"))?;
        match flag.as_str() {
            "--host" => {
                if value.contains(['/', '@', ':', '?', '#']) {
                    return Err("--host needs an IPv4 address or hostname; use --target for other HTTP origins".into());
                }
                c.targets.extend([
                    ("rust".into(), format!("http://{value}:18080")),
                    ("python".into(), format!("http://{value}:18081")),
                ]);
            }
            "--target" => {
                let (label, url) = value
                    .split_once('=')
                    .ok_or("Use --target NAME=http://HOST:PORT")?;
                if label.is_empty()
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                {
                    return Err("Target name must use letters, digits or hyphens".into());
                }
                c.targets.push((label.into(), url.into()));
            }
            "--count" => c.count = value.parse()?,
            "--satellites" => c.satellites = value.parse()?,
            "--threads" => c.threads = value.parse()?,
            "--connections" => c.connections = value.parse()?,
            "--output" => c.output = value.into(),
            "--cleanup" => c.cleanup = Some(value.into()),
            _ => return Err(format!("Unknown option {flag}").into()),
        }
    }
    if c.count == 0
        || c.count > 100_000
        || c.satellites == 0
        || c.satellites > 1000
        || !(1..=128).contains(&c.threads)
        || !(1..=128).contains(&c.connections)
    {
        return Err("Use count 1..100000, satellites 1..1000, threads/connections 1..128".into());
    }
    c.satellites = c.satellites.min(c.count);
    if c.cleanup.is_some() && !c.targets.is_empty() {
        return Err(
            "Cleanup uses the target recorded in its manifest; omit --host/--target".into(),
        );
    }
    if c.cleanup.is_none() && c.targets.is_empty() {
        return Err("Specify --host 10.0.0.14 or --target rust=http://10.0.0.14:18080".into());
    }
    Ok(c)
}
fn row(prefix: &str, i: usize, satellites: usize) -> Value {
    json!({ "satelliteId": format!("{prefix}-{}", i % satellites),
        "timestamp": format!("2026-12-04T{:02}:{:02}:{:02}.{:03}Z", i / 3600 % 24, i / 60 % 60, i % 60, i % 1000),
        "altitude": 300.0 + (i % 35000) as f64 / 10., "velocity": 3.0 + (i % 5000) as f64 / 1000.,
        "status": (["healthy", "warning", "critical"][i % 3]) })
}
async fn checked(
    c: &mut Connection,
    method: Method,
    path: &str,
    body: Bytes,
    status: u16,
) -> Result<sat_tel_bench::http::Reply> {
    let r = c.request(method, path, body).await?;
    if r.status != status {
        return Err(format!(
            "{path}: HTTP {}: {}",
            r.status,
            String::from_utf8_lossy(&r.body)
        )
        .into());
    }
    Ok(r)
}
async fn open(target: &Target) -> Result<Connection> {
    Connection::open(target, Duration::from_secs(10)).await
}
async fn cleanup(path: PathBuf, stop: Arc<AtomicBool>) -> Result<()> {
    let m: Manifest = serde_json::from_str(&fs::read_to_string(&path)?)?;
    if m.version != 1
        || !m.prefix.starts_with("load-")
        || !m
            .prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || m.prefix.len() > 50
        || !(1..=1000).contains(&m.satellites)
    {
        return Err("Invalid population manifest; nothing deleted".into());
    }
    let target = Target::resolve("cleanup", &m.target).await?;
    let mut c = open(&target).await?;
    let mut removed = 0;
    for shard in 0..m.satellites {
        let satellite = format!("{}-{shard}", m.prefix);
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(format!(
                    "Cleanup interrupted after {removed} deletes; rerun the same command"
                )
                .into());
            }
            let r = checked(
                &mut c,
                Method::GET,
                &format!("/telemetry?satelliteId={satellite}&limit=1000"),
                Bytes::new(),
                200,
            )
            .await?;
            let entries: Vec<Value> = serde_json::from_slice(&r.body)?;
            if entries.is_empty() {
                break;
            }
            for item in entries {
                if stop.load(Ordering::Relaxed) {
                    return Err(format!(
                        "Cleanup interrupted after {removed} deletes; rerun the same command"
                    )
                    .into());
                }
                if item["satelliteId"] != satellite || item["source"] != "manual" {
                    return Err("Cleanup ownership mismatch; stopped".into());
                }
                let id = item["id"].as_str().ok_or("Entry has no ID")?;
                if !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                    return Err("Invalid entry ID".into());
                }
                checked(
                    &mut c,
                    Method::DELETE,
                    &format!("/telemetry/{id}"),
                    Bytes::new(),
                    204,
                )
                .await?;
                removed += 1;
            }
        }
    }
    println!(
        "Removed {removed} generated readings from {}. Other satellite IDs were untouched.",
        m.target
    );
    Ok(())
}
async fn probe(
    c: &mut Connection,
    prefix: &str,
    count: usize,
    stop: &AtomicBool,
) -> Result<String> {
    let mut text = String::from(
        "\nViewer API fetch latency (25 sequential requests per case; excludes browser rendering)\nCase                         p50 ms     p95 ms     max ms\n",
    );
    let cases = [
        ("First page", "/telemetry?limit=6&offset=0".into()),
        (
            "Middle page",
            format!("/telemetry?limit=6&offset={}", (count / 12) * 6),
        ),
        (
            "Last page",
            format!(
                "/telemetry?limit=6&offset={}",
                count.saturating_sub(1) / 6 * 6
            ),
        ),
        (
            "Altitude ascending",
            "/telemetry?limit=6&sortBy=altitude&order=asc".into(),
        ),
        (
            "Velocity descending",
            "/telemetry?limit=6&sortBy=velocity&order=desc".into(),
        ),
        ("Health filter", "/telemetry?limit=6&status=critical".into()),
        (
            "Satellite filter",
            format!("/telemetry?limit=6&satelliteId={prefix}-0"),
        ),
    ];
    for (name, path) in cases {
        let mut timings = Vec::new();
        for _ in 0..25 {
            if stop.load(Ordering::Relaxed) {
                return Err(
                    "Viewer read checks interrupted; inserted rows remain available".into(),
                );
            }
            let start = Instant::now();
            let r = checked(c, Method::GET, &path, Bytes::new(), 200).await?;
            let values: Vec<Value> = serde_json::from_slice(&r.body)?;
            if values.len() > 6 || r.total.is_none() {
                return Err("Invalid paginated response".into());
            }
            timings.push(start.elapsed().as_secs_f64() * 1000.);
        }
        timings.sort_by(f64::total_cmp);
        text.push_str(&format!(
            "{name:27} {:9.2} {:10.2} {:10.2}\n",
            timings[12], timings[23], timings[24]
        ));
    }
    Ok(text)
}
async fn populate(c: &Config, target: &Target, stop: Arc<AtomicBool>, run: u128) -> Result<()> {
    let mut control = open(target).await?;
    let health: Value = serde_json::from_slice(
        &checked(&mut control, Method::GET, "/health", Bytes::new(), 200)
            .await?
            .body,
    )?;
    let before = health["telemetryEntries"]
        .as_u64()
        .ok_or("Missing telemetryEntries in /health")? as usize;
    let maximum = health["maxEntries"]
        .as_u64()
        .ok_or("Missing maxEntries: rebuild both backend images with this update first")?
        as usize;
    if c.count > maximum.saturating_sub(before) {
        return Err(format!("{}: requested {} new rows but only {} slots are free ({before}/{maximum} occupied). Clean up a previous generated run or increase MAX_ENTRIES and restart the store.", target.label, c.count, maximum.saturating_sub(before)).into());
    }
    let directory = c.output.join(format!("{run}-{}", target.label));
    fs::create_dir_all(&directory)?;
    let manifest_path = directory.join("manifest.json");
    let prefix = format!("load-{run}");
    let manifest = Manifest {
        version: 1,
        target: target.url.clone(),
        prefix: prefix.clone(),
        satellites: c.satellites,
        requested: c.count,
    };
    let mut manifest_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&manifest_path)?;
    manifest_file.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    manifest_file.sync_all()?;
    println!(
        "\n{}: adding {} readings across {} IDs to {} ({before}/{maximum} already stored)",
        target.label, c.count, c.satellites, target.url
    );
    println!(
        "Cleanup: ./run.sh telemetry-load --cleanup {}",
        manifest_path.display()
    );
    let next = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let (tx, mut rx) = mpsc::channel(128);
    let mut workers = JoinSet::new();
    let start = Instant::now();
    for _ in 0..c.connections.min(c.count) {
        let (target, prefix, next, failed, stop, tx) = (
            target.clone(),
            prefix.clone(),
            next.clone(),
            failed.clone(),
            stop.clone(),
            tx.clone(),
        );
        let (count, satellites) = (c.count, c.satellites);
        workers.spawn(async move {
            let result: Result<()> = async {
                let mut connection = open(&target).await?;
                while !stop.load(Ordering::Relaxed) && !failed.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        break;
                    }
                    let body = serde_json::to_vec(&row(&prefix, i, satellites))?;
                    let r = checked(
                        &mut connection,
                        Method::POST,
                        "/telemetry",
                        body.into(),
                        201,
                    )
                    .await?;
                    let item: Value = serde_json::from_slice(&r.body)?;
                    if !item["id"].is_string() {
                        return Err("POST response has no ID".into());
                    }
                    let _ = tx.send(Ok(())).await;
                }
                Ok(())
            }
            .await;
            if let Err(error) = result {
                failed.store(true, Ordering::Relaxed);
                let _ = tx.send(Err(error.to_string())).await;
            }
        });
    }
    drop(tx);
    let mut done = 0;
    let mut errors = Vec::new();
    while let Some(result) = rx.recv().await {
        match result {
            Ok(()) => {
                done += 1;
                if done % 1000 == 0 || done == c.count {
                    println!("  {done}/{} accepted", c.count);
                }
            }
            Err(e) => errors.push(e),
        }
    }
    while let Some(result) = workers.join_next().await {
        if let Err(e) = result {
            errors.push(e.to_string());
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let mut report = format!(
        "{} — retained telemetry dataset\nTarget: {}\nAccepted: {done}/{}\nElapsed: {elapsed:.2} s\nAccepted writes/s: {:.1}\nClient threads: {} · connections: {}\nFilter example: {prefix}-0\nCleanup: ./run.sh telemetry-load --cleanup {}\n",
        target.label,
        target.url,
        c.count,
        done as f64 / elapsed,
        c.threads,
        c.connections,
        manifest_path.display()
    );
    // Save write counts and cleanup instructions even if the subsequent read check fails.
    fs::write(directory.join("report.txt"), &report)?;
    if errors.is_empty() && done == c.count {
        let after: Value = serde_json::from_slice(
            &checked(&mut control, Method::GET, "/health", Bytes::new(), 200)
                .await?
                .body,
        )?;
        let count = after["telemetryEntries"]
            .as_u64()
            .ok_or("Missing final count")? as usize;
        report.push_str(&format!("Total entries now: {count}\n"));
        match probe(&mut control, &prefix, count, &stop).await {
            Ok(reads) => report.push_str(&reads),
            Err(error) => {
                report.push_str(&format!("Viewer read checks incomplete: {error}\n"));
                errors.push(error.to_string());
            }
        }
    } else {
        report.push_str(&format!("INCOMPLETE: {}\nNo writes were retried. A timed-out POST may have committed. Cleanup scans only this run's generated IDs, including uncertain writes.\n", errors.join("; ")));
    }
    fs::write(directory.join("report.txt"), &report)?;
    println!(
        "{report}\nReadable report: {}",
        directory.join("report.txt").display()
    );
    if done != c.count || !errors.is_empty() {
        return Err(
            "Population incomplete; retained rows and cleanup command are shown above".into(),
        );
    }
    Ok(())
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Native telemetry population and viewer API checks\n\n./run.sh telemetry-load --host 10.0.0.14 --count 10000 --threads 12\n./run.sh telemetry-load --target rust=http://10.0.0.14:18080 --count 1000\n./run.sh telemetry-load --cleanup results/viewer/RUN-rust/manifest.json\n\nOptions: --satellites 100 --connections 32 --output results/viewer\nRows remain until scoped cleanup or backend restart. Does not stop or configure Kubernetes."
        );
        return;
    }
    let result: Result<()> = (|| {
        let config = parse(args)?;
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(config.threads)
            .enable_all()
            .build()?
            .block_on(async {
                let stop = Arc::new(AtomicBool::new(false));
                let signal = stop.clone();
                tokio::spawn(async move {
                    if tokio::signal::ctrl_c().await.is_ok() {
                        signal.store(true, Ordering::Relaxed);
                    }
                });
                if let Some(path) = config.cleanup.clone() {
                    return cleanup(path, stop).await;
                }
                let run = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
                for (label, url) in &config.targets {
                    if stop.load(Ordering::Relaxed) {
                        return Err("Stopped before next backend".into());
                    }
                    populate(
                        &config,
                        &Target::resolve(label, url).await?,
                        stop.clone(),
                        run,
                    )
                    .await?;
                }
                Ok(())
            })
    })();
    if let Err(e) = result {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_invalid_limits_and_mixed_cleanup() {
        for args in [
            vec!["--host", "10.0.0.14", "--count", "0"],
            vec!["--host", "10.0.0.14", "--connections", "129"],
            vec!["--cleanup", "m.json", "--host", "10.0.0.14"],
        ] {
            assert!(parse(args.into_iter().map(str::to_owned).collect()).is_err());
        }
    }
    #[test]
    fn varied_rows_stay_in_owned_ids() {
        for i in 0..10000 {
            let item = row("load-test", i, 100);
            assert!(
                item["satelliteId"]
                    .as_str()
                    .unwrap()
                    .starts_with("load-test-")
            );
            assert!(item["altitude"].as_f64().unwrap() > 0.);
        }
    }
}
