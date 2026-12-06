use crate::Result;
use std::{path::PathBuf, time::Duration};

pub const HELP: &str = "Sat-Tel native LAN throughput tester

./run.sh bench-lan --host JETSON_LAN_IP [options]
./run.sh bench-lan --target rust=http://HOST:18080 --target python=http://HOST:18081

  --host HOST             shorthand for the two direct LAN ports, 18080 / 18081
  --target LABEL=URL      repeat for explicit HTTP origins; no proxy or TLS tunnel
  --threads N             native Tokio worker threads (default: available CPUs)
  --connections 8,32,128  simultaneous persistent HTTP/1.1 connections (default)
  --seconds N             measured seconds per trial (default: 10)
  --warmup N              unmeasured warmup seconds per trial (default: 2)
  --repeats N             repetitions with alternating target order (default: 3)
  --entries N             temporary telemetry rows per target (default: 200)
  --timeout N             request/connect timeout seconds (default: 5)
  --workloads get,list,crud  workload selection (default: all three)
  --output DIRECTORY     report directory (default: results/lan-TIMESTAMP)

Release mode only. No Docker, Kubernetes, Python, Node or GPU required on tester.
Ctrl-C stops new requests, drains outstanding work, cleans up this run's rows,
and saves an INCOMPLETE report. Never deletes another run's telemetry.
";

#[derive(Clone, Debug)]
pub struct Config {
    pub targets: Vec<(String, String)>,
    pub threads: usize,
    pub connections: Vec<usize>,
    pub seconds: Duration,
    pub warmup: Duration,
    pub timeout: Duration,
    pub repeats: usize,
    pub entries: usize,
    pub workloads: Vec<String>,
    pub output: PathBuf,
}

fn count(s: &str, min: usize, max: usize, name: &str) -> Result<usize> {
    let n: usize = s.parse()?;
    if !(min..=max).contains(&n) {
        return Err(format!("{name} must be {min}..{max}").into());
    }
    Ok(n)
}
fn seconds(s: &str, min: f64, name: &str) -> Result<Duration> {
    let n: f64 = s.parse()?;
    if !n.is_finite() || !(min..=3600.).contains(&n) {
        return Err(format!("{name} must be {min}..3600 seconds").into());
    }
    Ok(Duration::from_secs_f64(n))
}

impl Config {
    pub fn parse(args: &[String]) -> Result<Self> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();
        let mut c = Self {
            targets: vec![],
            threads: std::thread::available_parallelism()?.get(),
            connections: vec![8, 32, 128],
            seconds: Duration::from_secs(10),
            warmup: Duration::from_secs(2),
            timeout: Duration::from_secs(5),
            repeats: 3,
            entries: 200,
            workloads: vec!["get".into(), "list".into(), "crud".into()],
            output: format!("results/lan-{stamp}").into(),
        };
        let mut host = None;
        let mut i = 0;
        while i < args.len() {
            let key = &args[i];
            let val = args
                .get(i + 1)
                .ok_or_else(|| format!("Missing value for {key}"))?;
            match key.as_str() {
                "--host" => host = Some(val.clone()),
                "--target" => {
                    let (label, url) = val
                        .split_once('=')
                        .ok_or("Use --target LABEL=http://HOST:PORT")?;
                    if label.is_empty()
                        || label.len() > 24
                        || !label
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
                    {
                        return Err(
                            "Target labels must use 1..24 letters, digits, underscores or hyphens"
                                .into(),
                        );
                    }
                    c.targets.push((label.into(), url.into()));
                }
                "--threads" => c.threads = count(val, 1, 256, key)?,
                "--connections" => {
                    c.connections = val
                        .split(',')
                        .map(|v| count(v, 1, 1024, key))
                        .collect::<Result<_>>()?;
                    c.connections.sort_unstable();
                    c.connections.dedup();
                }
                "--seconds" => c.seconds = seconds(val, 0.1, key)?,
                "--warmup" => c.warmup = seconds(val, 0., key)?,
                "--timeout" => c.timeout = seconds(val, 0.1, key)?,
                "--repeats" => c.repeats = count(val, 1, 20, key)?,
                "--entries" => c.entries = count(val, 20, 5000, key)?,
                "--output" => c.output = val.into(),
                "--workloads" => {
                    c.workloads = val.split(',').map(str::to_owned).collect();
                    if c.workloads.is_empty()
                        || c.workloads
                            .iter()
                            .any(|v| !matches!(v.as_str(), "get" | "list" | "crud"))
                    {
                        return Err("Workloads: get,list,crud".into());
                    }
                    let mut unique = c.workloads.clone();
                    unique.sort();
                    unique.dedup();
                    if unique.len() != c.workloads.len() {
                        return Err("Duplicate workloads".into());
                    }
                }
                _ => return Err(format!("Unknown option {key}; use --help").into()),
            }
            i += 2;
        }
        if let Some(h) = host {
            if !c.targets.is_empty() {
                return Err("Choose --host or --target".into());
            }
            // Brackets also permit literal IPv6 addresses.
            let h = if h.contains(':') && !h.starts_with('[') {
                format!("[{h}]")
            } else {
                h
            };
            c.targets = vec![
                ("rust".into(), format!("http://{h}:18080")),
                ("python".into(), format!("http://{h}:18081")),
            ];
        }
        if c.targets.is_empty() {
            return Err("Supply --host JETSON_LAN_IP or --target LABEL=URL".into());
        }
        let mut labels = std::collections::HashSet::new();
        for (label, _) in &c.targets {
            if !labels.insert(label) {
                return Err("Duplicate target label".into());
            }
        }
        if c.targets.len() > 8 {
            return Err("At most 8 targets".into());
        }
        Ok(c)
    }
}
