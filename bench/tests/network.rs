use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use bytes::Bytes;
use hyper::Method;
use sat_tel_bench::{
    cli::Config,
    http::{Connection, Target},
    runner,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Default)]
struct Store {
    rows: Arc<Mutex<BTreeMap<String, Value>>>,
    seq: Arc<AtomicUsize>,
    get_count: Arc<AtomicUsize>,
    fail_gets: Arc<AtomicBool>,
}
async fn create(State(s): State<Store>, Json(mut v): Json<Value>) -> (StatusCode, Json<Value>) {
    let n = s.seq.fetch_add(1, Ordering::Relaxed);
    let id = format!("00000000-0000-0000-0000-{n:012x}");
    v["id"] = id.clone().into();
    // Match the real backends' floating-point representation of numeric fields.
    v["altitude"] = json!(v["altitude"].as_f64().unwrap());
    s.rows.lock().unwrap().insert(id, v.clone());
    (StatusCode::CREATED, Json(v))
}
async fn one(State(s): State<Store>, Path(id): Path<String>) -> (StatusCode, Json<Value>) {
    let count = s.get_count.fetch_add(1, Ordering::Relaxed);
    if s.fail_gets.load(Ordering::Relaxed) && count >= 9 {
        return (StatusCode::CREATED, Json(json!({"unexpected":"status"})));
    }
    match s.rows.lock().unwrap().get(&id) {
        Some(v) => (StatusCode::OK, Json(v.clone())),
        None => (StatusCode::NOT_FOUND, Json(json!({}))),
    }
}
async fn delete(State(s): State<Store>, Path(id): Path<String>) -> StatusCode {
    if s.rows.lock().unwrap().remove(&id).is_some() {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}
async fn list(
    State(s): State<Store>,
    Query(q): Query<BTreeMap<String, String>>,
) -> Json<Vec<Value>> {
    let mut rows = s
        .rows
        .lock()
        .unwrap()
        .values()
        .filter(|v| q.get("satelliteId").is_none_or(|n| v["satelliteId"] == *n))
        .cloned()
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| {
        b["altitude"]
            .as_f64()
            .unwrap()
            .total_cmp(&a["altitude"].as_f64().unwrap())
    });
    rows.truncate(
        q.get("limit")
            .and_then(|n| n.parse().ok())
            .unwrap_or(usize::MAX),
    );
    Json(rows)
}
async fn server() -> (String, Store, tokio::task::JoinHandle<()>) {
    let s = Store::default();
    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/empty", get(|| async { StatusCode::NO_CONTENT }))
        .route("/telemetry", post(create).get(list))
        .route("/telemetry/{id}", get(one).delete(delete))
        .route("/wrong", get(|| async { (StatusCode::CREATED, "wrong") }))
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                "late"
            }),
        )
        .route("/huge", get(|| async { "x".repeat(1024 * 1024 + 1) }))
        .with_state(s.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, s, task)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_sockets_all_workloads_and_selective_cleanup() {
    let (url, s, task) = server().await;
    s.rows.lock().unwrap().insert(
        "user".into(),
        json!({"id":"user","satelliteId":"EXISTING","altitude":9.}),
    );
    let out = std::env::temp_dir().join(format!(
        "sat-tel-native-test-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let args = vec![
        "--target".into(),
        format!("test={url}"),
        "--seconds".into(),
        "0.1".into(),
        "--warmup".into(),
        "0.02".into(),
        "--repeats".into(),
        "1".into(),
        "--connections".into(),
        "2,8".into(),
        "--entries".into(),
        "20".into(),
        "--output".into(),
        out.to_string_lossy().into(),
    ];
    assert!(
        runner::run(
            Config::parse(&args).unwrap(),
            Arc::new(AtomicBool::new(false))
        )
        .await
        .unwrap()
    );
    let report: Value =
        serde_json::from_slice(&std::fs::read(out.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["rows"].as_array().unwrap().len(), 6);
    for row in report["rows"].as_array().unwrap() {
        assert_eq!(row["errors"], 0);
        assert!(row["successes"].as_u64().unwrap() > 0);
        assert_eq!(row["reconnects"], 0);
        if row["workload"] == "crud" {
            assert_eq!(
                row["successes"].as_u64().unwrap(),
                3 * row["transactions"].as_u64().unwrap()
            );
        }
    }
    assert_eq!(s.rows.lock().unwrap().len(), 1);
    assert!(s.rows.lock().unwrap().contains_key("user"));
    for name in ["report.txt", "report.html", "trials.csv"] {
        assert!(out.join(name).is_file());
    }
    std::fs::remove_dir_all(out).unwrap();
    task.abort();
}

#[tokio::test]
async fn timeout_body_limit_status_and_reconnection() {
    let (url, _, task) = server().await;
    let target = Target::resolve("test", &url).await.unwrap();
    let mut c = Connection::open(&target, Duration::from_millis(20))
        .await
        .unwrap();
    assert!(
        c.checked(Method::GET, "/wrong", Bytes::new(), 200)
            .await
            .is_err()
    );
    assert!(c.request(Method::GET, "/slow", Bytes::new()).await.is_err());
    c.checked(Method::GET, "/health", Bytes::new(), 200)
        .await
        .unwrap();
    assert_eq!(c.connects, 2);
    assert!(c.request(Method::GET, "/huge", Bytes::new()).await.is_err());
    c.checked(Method::GET, "/health", Bytes::new(), 200)
        .await
        .unwrap();
    assert_eq!(c.connects, 3);
    task.abort();
}

#[test]
fn rejects_invalid_cli_values() {
    for args in [
        vec!["--host", "localhost", "--threads", "0"],
        vec!["--host", "localhost", "--seconds", "NaN"],
        vec!["--host", "localhost", "--connections", "0"],
        vec![
            "--target",
            "x=http://localhost",
            "--target",
            "x=http://localhost",
        ],
        vec!["--host", "localhost", "--workloads", "get,get"],
    ] {
        assert!(Config::parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()).is_err());
    }
}

#[tokio::test]
async fn rejects_proxy_paths_and_non_http_targets() {
    for url in [
        "https://localhost",
        "http://localhost/api/rust",
        "http://user:password@localhost",
        "http://localhost/?q=1",
    ] {
        assert!(Target::resolve("test", url).await.is_err());
    }
}

#[tokio::test]
async fn cancellation_saves_incomplete_and_cleans_seeded_rows() {
    let (url, s, task) = server().await;
    let out = std::env::temp_dir().join(format!(
        "sat-tel-cancel-test-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let args = vec![
        "--target".into(),
        format!("test={url}"),
        "--entries".into(),
        "20".into(),
        "--output".into(),
        out.to_string_lossy().into(),
    ];
    assert!(
        !runner::run(
            Config::parse(&args).unwrap(),
            Arc::new(AtomicBool::new(true))
        )
        .await
        .unwrap()
    );
    assert!(s.rows.lock().unwrap().is_empty());
    let report: Value =
        serde_json::from_slice(&std::fs::read(out.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["status"], "INCOMPLETE");
    std::fs::remove_dir_all(out).unwrap();
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unexpected_success_status_fails_trial_and_saves_errors() {
    let (url, s, task) = server().await;
    s.fail_gets.store(true, Ordering::Relaxed);
    let out = std::env::temp_dir().join(format!(
        "sat-tel-errors-test-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let args = vec![
        "--target".into(),
        format!("test={url}"),
        "--entries".into(),
        "20".into(),
        "--connections".into(),
        "2".into(),
        "--workloads".into(),
        "get".into(),
        "--seconds".into(),
        "0.1".into(),
        "--warmup".into(),
        "0".into(),
        "--output".into(),
        out.to_string_lossy().into(),
    ];
    assert!(
        !runner::run(
            Config::parse(&args).unwrap(),
            Arc::new(AtomicBool::new(false))
        )
        .await
        .unwrap()
    );
    let report: Value =
        serde_json::from_slice(&std::fs::read(out.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["status"], "FAILED");
    assert!(report["rows"][0]["errors"].as_u64().unwrap() > 0);
    assert_eq!(report["rows"][0]["successes"], 0);
    assert!(s.rows.lock().unwrap().is_empty());
    assert!(
        !std::fs::read_to_string(out.join("report.txt"))
            .unwrap()
            .contains("Observed throughput:")
    );
    std::fs::remove_dir_all(out).unwrap();
    task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn immediate_empty_responses_reuse_socket_without_cancellation() {
    let (url, _, task) = server().await;
    let target = Target::resolve("test", &url).await.unwrap();
    let mut c = Connection::open(&target, Duration::from_secs(2))
        .await
        .unwrap();
    for _ in 0..1000 {
        c.checked(Method::GET, "/empty", Bytes::new(), 204)
            .await
            .unwrap();
    }
    assert_eq!(c.connects, 1);
    task.abort();
}
