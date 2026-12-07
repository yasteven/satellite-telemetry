use crate::{
    config::OrbitSource,
    error::{ApiError, Result},
    manual_orbit::ManualOrbit,
    model::OrbitState,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinSet,
    time::{Instant, MissedTickBehavior},
};

const MAX_CSV_BYTES: usize = 2 * 1024 * 1024;
const MAX_SATELLITES: usize = 128;
const REFRESH_INTERVAL: Duration = Duration::from_secs(2 * 60 * 60);
const MAX_AGE_SECONDS: i64 = 7 * 24 * 60 * 60;
pub const EARTH_EQUATORIAL_RADIUS_KM: f64 = 6378.137;
pub const EARTH_POLAR_RADIUS_KM: f64 = 6356.752314245;

#[derive(Clone)]
struct Satellite {
    manual_id: Option<String>,
    elements: sgp4::Elements,
    constants: sgp4::Constants,
}
impl Satellite {
    fn id(&self) -> String {
        self.manual_id
            .clone()
            .unwrap_or_else(|| self.elements.norad_id.to_string())
    }
}
type Catalog = Vec<Satellite>;
const DEMO_CSV: &[u8] = include_bytes!("../assets/demo-orbits-20261204.csv");
const DEMO_START: &str = "2026-12-04T20:00:00Z";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrbitTrack {
    pub satellite_id: String,
    pub start_timestamp: DateTime<Utc>,
    pub period_minutes: f64,
    pub reference_frame: &'static str,
    pub points: Vec<OrbitState>,
}

type TrackCompletion = (oneshot::Sender<Result<OrbitTrack>>, Result<OrbitTrack>);

pub fn demo_samples() -> std::result::Result<Vec<OrbitState>, String> {
    let timestamp = DEMO_START
        .parse::<DateTime<Utc>>()
        .map_err(|e| e.to_string())?;
    parse_catalog(DEMO_CSV)?
        .iter()
        .map(|s| predict(s, timestamp, "demo_sgp4"))
        .collect()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedStatus {
    pub mode: &'static str,
    pub group: Option<String>,
    pub loading: bool,
    pub last_attempt: Option<DateTime<Utc>>,
    pub last_success: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub catalog_count: usize,
    pub unavailable_predictions: usize,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneFrame {
    pub timestamp: DateTime<Utc>,
    pub origin: &'static str,
    pub reference_frame: &'static str,
    pub earth_fixed_frame: &'static str,
    pub clock_mode: &'static str,
    pub position_unit: &'static str,
    pub velocity_unit: &'static str,
    pub earth_equatorial_radius_km: f64,
    pub earth_polar_radius_km: f64,
    pub satellites: Vec<OrbitState>,
    pub feed: FeedStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SatelliteInfo {
    pub satellite_id: String,
    pub name: String,
    pub element_epoch: DateTime<Utc>,
}
#[derive(Serialize)]
pub struct SatelliteList {
    pub satellites: Vec<SatelliteInfo>,
    pub feed: FeedStatus,
}

enum Command {
    GetManual(String, oneshot::Sender<Result<ManualOrbit>>),
    PutManual(String, ManualOrbit, oneshot::Sender<Result<ManualOrbit>>),
    Scene(oneshot::Sender<SceneFrame>),
    List(oneshot::Sender<SatelliteList>),
    Sample(String, oneshot::Sender<Result<OrbitState>>),
    Track(
        String,
        Option<DateTime<Utc>>,
        oneshot::Sender<Result<OrbitTrack>>,
    ),
}

#[derive(Clone)]
pub struct OrbitHandle {
    tx: mpsc::Sender<Command>,
}

impl OrbitHandle {
    async fn request<T>(&self, make: impl FnOnce(oneshot::Sender<T>) -> Command) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .try_send(make(tx))
            .map_err(|_| ApiError::unavailable("Orbit mailbox is full or stopped"))?;
        tokio::time::timeout(Duration::from_secs(3), rx)
            .await
            .map_err(|_| ApiError::unavailable("Orbit response timed out"))?
            .map_err(|_| ApiError::unavailable("Orbit actor stopped"))
    }
    pub async fn manual(&self, id: String) -> Result<ManualOrbit> {
        self.request(|tx| Command::GetManual(id, tx)).await?
    }
    pub async fn put_manual(&self, id: String, orbit: ManualOrbit) -> Result<ManualOrbit> {
        self.request(|tx| Command::PutManual(id, orbit, tx)).await?
    }
    pub async fn scene(&self) -> Result<SceneFrame> {
        self.request(Command::Scene).await
    }
    pub async fn list(&self) -> Result<SatelliteList> {
        self.request(Command::List).await
    }
    pub async fn sample(&self, id: String) -> Result<OrbitState> {
        self.request(|tx| Command::Sample(id, tx)).await?
    }
    pub async fn track(&self, id: String, timestamp: Option<DateTime<Utc>>) -> Result<OrbitTrack> {
        self.request(|tx| Command::Track(id, timestamp, tx)).await?
    }
}

pub struct OrbitActor {
    source: OrbitSource,
    client: reqwest::Client,
    catalog: Catalog,
    manual: BTreeMap<String, (ManualOrbit, Satellite)>,
    frame: Vec<OrbitState>,
    frame_time: DateTime<Utc>,
    status: FeedStatus,
    rx: mpsc::Receiver<Command>,
    stop: oneshot::Receiver<()>,
    jobs: JoinSet<std::result::Result<Catalog, String>>,
    track_jobs: JoinSet<TrackCompletion>,
    started: Instant,
    refresh: tokio::time::Interval,
    cadence: tokio::time::Interval,
}

impl OrbitActor {
    pub fn new(
        source: OrbitSource,
    ) -> std::result::Result<(OrbitHandle, oneshot::Sender<()>, Self), reqwest::Error> {
        let (tx, rx) = mpsc::channel(128);
        let (stop_tx, stop) = oneshot::channel();
        let (mode, group) = match &source {
            OrbitSource::Off => ("off", None),
            OrbitSource::Demo => ("demo", None),
            OrbitSource::Celestrak { group } => ("celestrak", Some(group.clone())),
            OrbitSource::CsvFile(_) => ("csv_file", None),
        };
        let client = reqwest::Client::builder()
            .user_agent("satellite-telemetry-demo/0.1")
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .build()?;
        let mut refresh = tokio::time::interval_at(Instant::now(), REFRESH_INTERVAL);
        refresh.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut cadence = tokio::time::interval(Duration::from_secs(1));
        cadence.set_missed_tick_behavior(MissedTickBehavior::Skip);
        Ok((
            OrbitHandle { tx },
            stop_tx,
            Self {
                source,
                client,
                catalog: vec![],
                manual: BTreeMap::new(),
                frame: vec![],
                frame_time: Utc::now(),
                rx,
                stop,
                status: FeedStatus {
                    mode,
                    group,
                    loading: false,
                    last_attempt: None,
                    last_success: None,
                    last_error: None,
                    catalog_count: 0,
                    unavailable_predictions: 0,
                },
                jobs: JoinSet::new(),
                track_jobs: JoinSet::new(),
                started: Instant::now(),
                refresh,
                cadence,
            },
        ))
    }

    pub async fn run(mut self) {
        loop {
            tokio::select! {
                _ = &mut self.stop => break,
                command = self.rx.recv() => match command {
                    Some(command) => self.handle(command),
                    None => break,
                },
                _ = self.refresh.tick() => self.begin_fetch(),
                completion = self.jobs.join_next(), if !self.jobs.is_empty() => {
                    if let Some(completion) = completion {
                        self.complete_fetch(completion.unwrap_or_else(|error| Err(format!("Fetch worker failed: {error}"))));
                    }
                },
                completion = self.track_jobs.join_next(), if !self.track_jobs.is_empty() => {
                    match completion {
                        Some(Ok((reply, result))) => { let _ = reply.send(result); },
                        Some(Err(error)) => tracing::warn!(%error, "Track worker failed"),
                        None => {},
                    }
                },
                _ = self.cadence.tick() => self.update_frame(self.clock_time()),
            }
        }
        // Shutdown is outside the select handlers; the actor owns and observes
        // every fetch worker, including cancellation of a stalled download.
        self.jobs.shutdown().await;
        self.track_jobs.shutdown().await;
    }

    fn begin_fetch(&mut self) {
        if matches!(self.source, OrbitSource::Off) || !self.jobs.is_empty() {
            return;
        }
        // Local snapshots are loaded once. Live requests are only scheduled by
        // the persistent two-hour timer, never by an API request or retry loop.
        if matches!(self.source, OrbitSource::CsvFile(_) | OrbitSource::Demo)
            && self.status.last_attempt.is_some()
        {
            return;
        }
        self.status.loading = true;
        self.status.last_attempt = Some(Utc::now());
        let source = self.source.clone();
        let client = self.client.clone();
        self.jobs
            .spawn(async move { fetch_catalog(source, client).await });
    }

    fn complete_fetch(&mut self, result: std::result::Result<Catalog, String>) {
        self.status.loading = false;
        match result {
            Ok(catalog) => {
                self.catalog = catalog
                    .into_iter()
                    .filter(|s| !self.manual.contains_key(&s.id()))
                    .collect();
                self.status.catalog_count = self.catalog.len();
                self.status.last_success = Some(Utc::now());
                self.status.last_error = None;
                tracing::info!(satellites = self.catalog.len(), "Orbital elements loaded");
                self.update_frame(self.clock_time());
            }
            Err(error) => {
                tracing::warn!(%error, "Keeping previous orbital elements");
                self.status.last_error = Some(error);
            }
        }
    }

    fn source_label(&self) -> &'static str {
        match self.source {
            OrbitSource::Celestrak { .. } => "celestrak_sgp4",
            OrbitSource::Demo => "demo_sgp4",
            _ => "csv_sgp4",
        }
    }

    fn clock_time(&self) -> DateTime<Utc> {
        if matches!(self.source, OrbitSource::Demo) {
            DEMO_START
                .parse::<DateTime<Utc>>()
                .expect("bundled replay epoch")
                + chrono::Duration::from_std(self.started.elapsed()).unwrap_or_default()
        } else {
            Utc::now()
        }
    }

    fn find(&self, id: &str) -> Option<&Satellite> {
        self.manual
            .get(id)
            .map(|(_, s)| s)
            .or_else(|| self.catalog.iter().find(|s| s.id() == id))
    }

    fn put_manual(&mut self, id: String, orbit: ManualOrbit) -> Result<ManualOrbit> {
        if self.catalog.iter().any(|s| s.id() == id) {
            return Err(ApiError::new(
                axum::http::StatusCode::CONFLICT,
                "catalog_id",
                "Choose a manual satellite ID that is not in the catalog",
            ));
        }
        if !self.manual.contains_key(&id) && self.manual.len() >= 128 {
            return Err(ApiError::new(
                axum::http::StatusCode::CONFLICT,
                "orbit_full",
                "At most 128 manual orbits are supported",
            ));
        }
        let orbit = orbit.validate()?;
        let elements = orbit.elements()?;
        let constants = sgp4::Constants::from_elements(&elements)
            .map_err(|e| ApiError::invalid(e.to_string()))?;
        let satellite = Satellite {
            manual_id: Some(id.clone()),
            elements,
            constants,
        };
        // Validate at the running scene clock before changing an existing orbit.
        predict(&satellite, self.clock_time(), "manual_sgp4").map_err(ApiError::invalid)?;
        self.manual.insert(id, (orbit.clone(), satellite));
        self.update_frame(self.clock_time());
        Ok(orbit)
    }

    fn update_frame(&mut self, timestamp: DateTime<Utc>) {
        let source = self.source_label();
        self.frame = self
            .catalog
            .iter()
            .filter_map(|satellite| predict(satellite, timestamp, source).ok())
            .collect();
        self.frame.extend(
            self.manual
                .values()
                .filter_map(|(_, satellite)| predict(satellite, timestamp, "manual_sgp4").ok()),
        );
        self.status.catalog_count = self.catalog.len() + self.manual.len();
        self.status.unavailable_predictions = self.status.catalog_count - self.frame.len();
        self.frame_time = timestamp;
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::GetManual(id, tx) => {
                let _ = tx.send(
                    self.manual
                        .get(&id)
                        .map(|(o, _)| o.clone())
                        .ok_or_else(|| ApiError::missing("Manual orbit not found")),
                );
            }
            Command::PutManual(id, orbit, tx) => {
                if !tx.is_closed() {
                    let _ = tx.send(self.put_manual(id, orbit));
                }
            }
            Command::Scene(tx) => {
                let _ = tx.send(SceneFrame {
                    timestamp: self.frame_time,
                    origin: "earth_center",
                    reference_frame: "TEME",
                    earth_fixed_frame: "PEF",
                    clock_mode: if matches!(self.source, OrbitSource::Demo) {
                        "archive"
                    } else {
                        "live"
                    },
                    position_unit: "km",
                    velocity_unit: "km/s",
                    earth_equatorial_radius_km: EARTH_EQUATORIAL_RADIUS_KM,
                    earth_polar_radius_km: EARTH_POLAR_RADIUS_KM,
                    satellites: self.frame.clone(),
                    feed: self.status.clone(),
                });
            }
            Command::List(tx) => {
                let satellites = self
                    .catalog
                    .iter()
                    .chain(self.manual.values().map(|(_, s)| s))
                    .map(|s| SatelliteInfo {
                        satellite_id: s.id(),
                        name: s
                            .elements
                            .object_name
                            .clone()
                            .unwrap_or_else(|| s.elements.norad_id.to_string()),
                        element_epoch: s.elements.datetime.and_utc(),
                    })
                    .collect();
                let _ = tx.send(SatelliteList {
                    satellites,
                    feed: self.status.clone(),
                });
            }
            Command::Sample(id, tx) => {
                let result = if self.catalog.is_empty() && self.manual.is_empty() {
                    Err(ApiError::unavailable(
                        "No orbital catalog is loaded; enable a feed and inspect GET /satellites",
                    ))
                } else if let Some(satellite) = self.find(&id) {
                    predict(satellite, self.clock_time(), self.source_label())
                        .map_err(ApiError::unavailable)
                } else {
                    Err(ApiError::missing(
                        "Satellite is not present in the loaded catalog",
                    ))
                };
                let _ = tx.send(result);
            }
            Command::Track(id, timestamp, reply) => {
                if self.catalog.is_empty() && self.manual.is_empty() {
                    let _ = reply.send(Err(ApiError::unavailable("No orbital catalog is loaded")));
                } else if self.track_jobs.len() >= 4 {
                    let _ = reply.send(Err(ApiError::unavailable(
                        "Track workers are busy; retry shortly",
                    )));
                } else if let Some(satellite) = self.find(&id).cloned() {
                    let timestamp = timestamp.unwrap_or_else(|| self.clock_time());
                    let source = self.source_label();
                    // CPU work is bounded to 181 samples and four owned jobs.
                    // The callback returns immediately; completion is another lane.
                    self.track_jobs.spawn_blocking(move || {
                        let result = make_track(satellite, timestamp, source);
                        (reply, result)
                    });
                } else {
                    let _ = reply.send(Err(ApiError::missing(
                        "Satellite is not present in the loaded catalog",
                    )));
                }
            }
        }
    }
}

async fn fetch_catalog(
    source: OrbitSource,
    client: reqwest::Client,
) -> std::result::Result<Catalog, String> {
    let bytes = match source {
        OrbitSource::Off => return Ok(vec![]),
        OrbitSource::Demo => DEMO_CSV.to_vec(),
        OrbitSource::CsvFile(path) => {
            use tokio::io::AsyncReadExt;
            let file = tokio::fs::File::open(path)
                .await
                .map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            file.take((MAX_CSV_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
                .await
                .map_err(|e| e.to_string())?;
            bytes
        }
        OrbitSource::Celestrak { group } => {
            let mut response = client
                .get("https://celestrak.org/NORAD/elements/gp.php")
                .query(&[("GROUP", group.as_str()), ("FORMAT", "csv")])
                .send()
                .await
                .map_err(|e| e.to_string())?
                .error_for_status()
                .map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
                if bytes.len() + chunk.len() > MAX_CSV_BYTES {
                    return Err("Orbital CSV exceeds 2 MiB".into());
                }
                bytes.extend_from_slice(&chunk);
            }
            bytes
        }
    };
    if bytes.len() > MAX_CSV_BYTES {
        return Err("Orbital CSV exceeds 2 MiB".into());
    }
    parse_catalog(&bytes)
}

fn parse_catalog(bytes: &[u8]) -> std::result::Result<Catalog, String> {
    let mut reader = csv::Reader::from_reader(bytes);
    let mut catalog = Vec::new();
    let mut ids = BTreeSet::new();
    for record in reader.deserialize::<sgp4::Elements>() {
        let elements = record.map_err(|e| format!("Invalid GP CSV: {e}"))?;
        if !ids.insert(elements.norad_id) {
            continue;
        }
        if catalog.len() == MAX_SATELLITES {
            return Err("Demo supports at most 128 satellites; choose a smaller group".into());
        }
        let constants =
            sgp4::Constants::from_elements(&elements).map_err(|e| format!("Invalid orbit: {e}"))?;
        catalog.push(Satellite {
            manual_id: None,
            elements,
            constants,
        });
    }
    if catalog.is_empty() {
        return Err("Orbital catalog is empty".into());
    }
    Ok(catalog)
}

fn predict(
    satellite: &Satellite,
    timestamp: DateTime<Utc>,
    source: &'static str,
) -> std::result::Result<OrbitState, String> {
    let epoch = satellite.elements.datetime.and_utc();
    let age = timestamp.signed_duration_since(epoch);
    if age.num_seconds().abs() > MAX_AGE_SECONDS {
        return Err("Orbital elements are more than seven days from the requested time; refresh the catalog".into());
    }
    let minutes = age.num_microseconds().ok_or("Timestamp out of range")? as f64 / 60_000_000.0;
    let state = satellite
        .constants
        .propagate(sgp4::MinutesSinceEpoch(minutes))
        .map_err(|e| e.to_string())?;
    let altitude = ellipsoid_altitude(state.position);
    let velocity = state.velocity.iter().map(|x| x * x).sum::<f64>().sqrt();
    if !state
        .position
        .iter()
        .chain(state.velocity.iter())
        .all(|v| v.is_finite())
        || !altitude.is_finite()
        || altitude <= 0.0
        || !velocity.is_finite()
        || velocity <= 0.0
    {
        return Err("Predicted state is not a valid above-surface satellite state".into());
    }
    let earth_fixed_position_km = teme_to_earth_fixed(state.position, timestamp);
    let [x, y, z] = earth_fixed_position_km;
    let a = EARTH_EQUATORIAL_RADIUS_KM;
    let b = EARTH_POLAR_RADIUS_KM;
    let p = x.hypot(y);
    let theta = (z * a).atan2(p * b);
    let latitude = (z + (a * a - b * b) / b * theta.sin().powi(3))
        .atan2(p - (a * a - b * b) / a * theta.cos().powi(3))
        .to_degrees();
    Ok(OrbitState {
        satellite_id: satellite.id(),
        name: satellite
            .elements
            .object_name
            .clone()
            .unwrap_or_else(|| satellite.elements.norad_id.to_string()),
        timestamp,
        element_epoch: epoch,
        position_km: state.position,
        velocity_km_s: state.velocity,
        earth_fixed_position_km,
        latitude,
        longitude: y.atan2(x).to_degrees(),
        altitude,
        velocity,
        reference_frame: "TEME",
        source: if satellite.manual_id.is_some() {
            "manual_sgp4"
        } else {
            source
        },
        stale: age.num_seconds().abs() > 3 * 24 * 60 * 60,
    })
}

/// TEME -> pseudo-Earth-fixed via GMST. UTC approximates UT1 and polar motion
/// is neglected; both browser modes use this same documented demo convention.
fn teme_to_earth_fixed([x, y, z]: [f64; 3], timestamp: DateTime<Utc>) -> [f64; 3] {
    let jd = timestamp.timestamp_millis() as f64 / 86_400_000.0 + 2_440_587.5;
    let t = (jd - 2_451_545.0) / 36525.0;
    let angle = (280.46061837 + 360.98564736629 * (jd - 2_451_545.0) + 0.000387933 * t * t
        - t * t * t / 38_710_000.0)
        .rem_euclid(360.0)
        .to_radians();
    [
        angle.cos() * x + angle.sin() * y,
        -angle.sin() * x + angle.cos() * y,
        z,
    ]
}

fn make_track(
    satellite: Satellite,
    timestamp: DateTime<Utc>,
    source: &'static str,
) -> Result<OrbitTrack> {
    let period_minutes = 1440.0 / satellite.elements.mean_motion;
    if !period_minutes.is_finite() || !(1.0..=2880.0).contains(&period_minutes) {
        return Err(ApiError::invalid(
            "Orbit period is outside the demo's supported range",
        ));
    }
    let points = (0..=180)
        .map(|i| {
            let time = timestamp
                + chrono::Duration::milliseconds(
                    (period_minutes * 60_000.0 * i as f64 / 180.0) as i64,
                );
            predict(&satellite, time, source).map_err(ApiError::unavailable)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(OrbitTrack {
        satellite_id: satellite.id(),
        start_timestamp: timestamp,
        period_minutes,
        reference_frame: "PEF",
        points,
    })
}

/// Bowring's geodetic conversion. Longitude is unnecessary for altitude: the
/// TEME-to-Earth rotation about Z preserves cylindrical radius and Z. WGS84
/// ellipsoid height is deliberately distinct from radius minus mean Earth radius.
fn ellipsoid_altitude([x, y, z]: [f64; 3]) -> f64 {
    let a = EARTH_EQUATORIAL_RADIUS_KM;
    let b = EARTH_POLAR_RADIUS_KM;
    let p = x.hypot(y);
    if p < 1e-10 {
        return z.abs() - b;
    }
    let e2 = 1.0 - (b * b) / (a * a);
    let ep2 = (a * a - b * b) / (b * b);
    let theta = (z * a).atan2(p * b);
    let latitude = (z + ep2 * b * theta.sin().powi(3)).atan2(p - e2 * a * theta.cos().powi(3));
    let n = a / (1.0 - e2 * latitude.sin().powi(2)).sqrt();
    p * latitude.cos() + z * latitude.sin() - n * (1.0 - e2 * latitude.sin().powi(2))
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/stations-20261204.csv");

    #[test]
    fn earth_rotation_at_j2000_preserves_radius_and_north_axis() {
        let timestamp = "2000-01-01T12:00:00Z".parse().unwrap();
        let position = teme_to_earth_fixed([7000.0, 0.0, 123.0], timestamp);
        // Greenwich mean sidereal angle at J2000 noon: 280.46061837 degrees.
        let angle = 280.46061837_f64.to_radians();
        assert!((position[0] - 7000.0 * angle.cos()).abs() < 1e-8);
        assert!((position[1] + 7000.0 * angle.sin()).abs() < 1e-8);
        assert_eq!(position[2], 123.0);
        assert!((position[0].hypot(position[1]) - 7000.0).abs() < 1e-8);
    }

    #[test]
    fn archive_coordinates_are_finite_and_track_covers_one_period() {
        let satellite = parse_catalog(DEMO_CSV).unwrap().remove(0);
        let timestamp = DEMO_START.parse().unwrap();
        let track = make_track(satellite, timestamp, "demo_sgp4").unwrap();
        assert_eq!(track.points.len(), 181);
        assert!((90.0..95.0).contains(&track.period_minutes));
        assert_eq!(track.points[0].timestamp, timestamp);
        let elapsed = track.points.last().unwrap().timestamp - timestamp;
        assert!(
            (elapsed.num_milliseconds() as f64 / 60_000.0 - track.period_minutes).abs() < 0.0001
        );
        for state in track.points {
            assert!((-90.0..=90.0).contains(&state.latitude));
            assert!((-180.0..=180.0).contains(&state.longitude));
            let norm = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
            assert!((norm(state.position_km) - norm(state.earth_fixed_position_km)).abs() < 1e-8);
        }
    }

    #[test]
    fn real_gp_csv_propagates_at_its_recorded_epoch() {
        let catalog = parse_catalog(FIXTURE).unwrap();
        assert_eq!(catalog.len(), 2);
        let iss = &catalog[0];
        let epoch = iss.elements.datetime.and_utc();
        let state = predict(iss, epoch, "test").unwrap();
        assert_eq!(state.satellite_id, "25544");
        assert!((350.0..500.0).contains(&state.altitude));
        assert!((7.0..8.0).contains(&state.velocity));
        assert!(!state.stale);
        let later = predict(iss, epoch + chrono::Duration::minutes(10), "test").unwrap();
        let displacement = state
            .position_km
            .iter()
            .zip(later.position_km)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!((4000.0..5000.0).contains(&displacement));
    }

    #[test]
    fn old_orbits_are_flagged_then_refused_instead_of_presented_as_current() {
        let catalog = parse_catalog(FIXTURE).unwrap();
        let satellite = &catalog[0];
        let epoch = satellite.elements.datetime.and_utc();
        assert!(
            predict(satellite, epoch + chrono::Duration::days(4), "test")
                .unwrap()
                .stale
        );
        assert!(predict(satellite, epoch + chrono::Duration::days(8), "test").is_err());
        assert!(predict(satellite, epoch - chrono::Duration::days(8), "test").is_err());
    }

    #[test]
    fn ellipsoid_altitude_handles_equator_poles_and_mid_latitude() {
        let a = EARTH_EQUATORIAL_RADIUS_KM;
        let b = EARTH_POLAR_RADIUS_KM;
        assert!((ellipsoid_altitude([a + 400.0, 0.0, 0.0]) - 400.0).abs() < 1e-8);
        assert!((ellipsoid_altitude([0.0, 0.0, -b - 400.0]) - 400.0).abs() < 1e-8);
        let latitude = std::f64::consts::FRAC_PI_4;
        let e2 = 1.0 - b * b / (a * a);
        let n = a / (1.0 - e2 * latitude.sin().powi(2)).sqrt();
        let p = (n + 400.0) * latitude.cos();
        let z = (n * (1.0 - e2) + 400.0) * latitude.sin();
        assert!((ellipsoid_altitude([p, 0.0, z]) - 400.0).abs() < 1e-6);
    }

    #[test]
    fn empty_and_malformed_catalogs_are_rejected() {
        assert!(parse_catalog(b"").is_err());
        assert!(parse_catalog(b"<html>upstream error</html>").is_err());
    }

    #[tokio::test]
    async fn failed_refresh_preserves_last_good_catalog() {
        let (_, _, mut actor) = OrbitActor::new(OrbitSource::Off).unwrap();
        actor.complete_fetch(Ok(parse_catalog(FIXTURE).unwrap()));
        let success = actor.status.last_success;
        actor.complete_fetch(Err("upstream unavailable".into()));
        assert_eq!(actor.catalog.len(), 2);
        assert_eq!(actor.status.last_success, success);
        assert_eq!(
            actor.status.last_error.as_deref(),
            Some("upstream unavailable")
        );
    }

    #[tokio::test]
    async fn stalled_fetch_does_not_block_commands_or_shutdown() {
        let (handle, stop, mut actor) = OrbitActor::new(OrbitSource::Off).unwrap();
        actor.status.loading = true;
        let (completed_tx, completed_rx) = oneshot::channel::<Catalog>();
        actor
            .jobs
            .spawn(async move { completed_rx.await.map_err(|_| "cancelled".into()) });
        let running = tokio::spawn(actor.run());
        let scene = tokio::time::timeout(Duration::from_millis(200), handle.scene())
            .await
            .unwrap()
            .unwrap();
        assert!(scene.feed.loading);
        assert_eq!(handle.list().await.unwrap().satellites.len(), 0);
        stop.send(()).unwrap();
        tokio::time::timeout(Duration::from_millis(200), running)
            .await
            .unwrap()
            .unwrap();
        // JoinSet cancellation dropped the stalled worker's receiver.
        assert!(completed_tx.is_closed());
    }
}
