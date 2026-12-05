use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, StatusCode},
};
use satellite_telemetry::{
    config::{Config, OrbitSource},
    runtime::Backend,
};
use serde_json::{Value, json};
use tower::ServiceExt;

fn entry(id: &str, altitude: f64, status: &str) -> Value {
    json!({"satelliteId": id, "timestamp": "2026-12-04T12:30:00Z", "altitude": altitude, "velocity": 7.66, "status": status})
}

async fn request(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, headers, body)
}

#[tokio::test]
async fn create_read_delete_and_runtime_persistence() {
    let backend = Backend::new(&Config::default()).unwrap();
    let app = &backend.router;
    assert_eq!(request(app, "GET", "/telemetry", None).await.2, json!([]));
    let (status, headers, created) = request(
        app,
        "POST",
        "/telemetry",
        Some(entry("25544", 420.0, "healthy")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let path = format!("/telemetry/{}", created["id"].as_str().unwrap());
    assert_eq!(headers["location"], path);
    assert_eq!(created["source"], "manual");
    assert_eq!(request(app, "GET", &path, None).await.2, created);
    assert_eq!(
        request(app, "GET", "/telemetry", None).await.2,
        json!([created])
    );
    assert_eq!(
        request(app, "DELETE", &path, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        request(app, "GET", &path, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(app, "DELETE", &path, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(request(app, "GET", "/telemetry", None).await.2, json!([]));
    backend.shutdown().await;
}

#[tokio::test]
async fn same_satellite_has_independent_entry_ids() {
    let backend = Backend::new(&Config::default()).unwrap();
    let first = request(
        &backend.router,
        "POST",
        "/telemetry",
        Some(entry("25544", 420.0, "healthy")),
    )
    .await
    .2;
    let second = request(
        &backend.router,
        "POST",
        "/telemetry",
        Some(entry("25544", 421.0, "critical")),
    )
    .await
    .2;
    assert_ne!(first["id"], second["id"]);
    let path = format!("/telemetry/{}", first["id"].as_str().unwrap());
    request(&backend.router, "DELETE", &path, None).await;
    assert_eq!(
        request(&backend.router, "GET", "/telemetry?satelliteId=25544", None)
            .await
            .2,
        json!([second])
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn filters_combine_before_pagination_and_total_counts_all_matches() {
    let backend = Backend::new(&Config::default()).unwrap();
    for (id, altitude, status) in [
        ("A", 400.0, "healthy"),
        ("A", 410.0, "critical"),
        ("A", 420.0, "healthy"),
        ("B", 430.0, "healthy"),
    ] {
        assert_eq!(
            request(
                &backend.router,
                "POST",
                "/telemetry",
                Some(entry(id, altitude, status))
            )
            .await
            .0,
            StatusCode::CREATED
        );
    }
    for (query, count) in [
        ("satelliteId=A", 3),
        ("status=healthy", 3),
        ("satelliteId=A&status=healthy", 2),
        ("satelliteId=C", 0),
    ] {
        let (status, _, values) =
            request(&backend.router, "GET", &format!("/telemetry?{query}"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(values.as_array().unwrap().len(), count);
    }
    let (_, headers, values) = request(
        &backend.router,
        "GET",
        "/telemetry?satelliteId=A&status=healthy&limit=1&offset=1&sortBy=altitude&order=asc",
        None,
    )
    .await;
    assert_eq!(headers["x-total-count"], "2");
    assert_eq!(values.as_array().unwrap().len(), 1);
    assert_eq!(values[0]["altitude"], 420.0);
    let (_, headers, values) = request(&backend.router, "GET", "/telemetry?offset=999", None).await;
    assert_eq!(headers["x-total-count"], "4");
    assert_eq!(values, json!([]));
    backend.shutdown().await;
}

#[tokio::test]
async fn sorting_uses_instants_and_numeric_values_with_stable_ties() {
    let backend = Backend::new(&Config::default()).unwrap();
    for (id, time, velocity) in [
        ("early", "2026-12-04T13:00:00+02:00", 8.0),
        ("late", "2026-12-04T12:00:00Z", 7.0),
    ] {
        let mut input = entry(id, 420.0, "healthy");
        input["timestamp"] = time.into();
        input["velocity"] = velocity.into();
        request(&backend.router, "POST", "/telemetry", Some(input)).await;
    }
    let values = request(&backend.router, "GET", "/telemetry?order=asc", None)
        .await
        .2;
    assert_eq!(values[0]["satelliteId"], "early");
    assert_eq!(values[0]["timestamp"], "2026-12-04T11:00:00Z");
    let values = request(
        &backend.router,
        "GET",
        "/telemetry?sortBy=velocity&order=asc",
        None,
    )
    .await
    .2;
    assert_eq!(values[0]["satelliteId"], "late");
    let first = request(
        &backend.router,
        "GET",
        "/telemetry?sortBy=altitude&limit=1",
        None,
    )
    .await
    .2;
    let again = request(
        &backend.router,
        "GET",
        "/telemetry?sortBy=altitude&limit=1",
        None,
    )
    .await
    .2;
    let next = request(
        &backend.router,
        "GET",
        "/telemetry?sortBy=altitude&limit=1&offset=1",
        None,
    )
    .await
    .2;
    assert_eq!(first, again);
    assert_ne!(first[0]["id"], next[0]["id"]);
    backend.shutdown().await;
}

#[tokio::test]
async fn invalid_timestamps_and_nonpositive_numbers_are_rejected() {
    let backend = Backend::new(&Config::default()).unwrap();
    for timestamp in [
        "",
        "yesterday",
        "2026-02-30T00:00:00Z",
        "2026-12-04",
        "2026-12-04T12:00:00",
        "2026-12-04T25:00:00Z",
    ] {
        let mut input = entry("A", 400.0, "healthy");
        input["timestamp"] = timestamp.into();
        let (status, _, value) = request(&backend.router, "POST", "/telemetry", Some(input)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
        assert_eq!(value["error"]["code"], "invalid_request");
    }
    for field in ["altitude", "velocity"] {
        for invalid in [
            json!(0),
            json!(-0.5),
            json!("NaN"),
            json!("420"),
            Value::Null,
        ] {
            let mut input = entry("A", 400.0, "healthy");
            input[field] = invalid;
            assert_eq!(
                request(&backend.router, "POST", "/telemetry", Some(input))
                    .await
                    .0,
                StatusCode::BAD_REQUEST
            );
        }
    }
    assert_eq!(
        request(&backend.router, "GET", "/telemetry", None).await.2,
        json!([])
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn required_fields_blank_ids_and_unknown_fields_are_validated() {
    let backend = Backend::new(&Config::default()).unwrap();
    for field in ["satelliteId", "timestamp", "altitude", "velocity", "status"] {
        let mut input = entry("A", 400.0, "healthy");
        input.as_object_mut().unwrap().remove(field);
        assert_eq!(
            request(&backend.router, "POST", "/telemetry", Some(input))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    for field in ["satelliteId", "status"] {
        let mut input = entry("A", 400.0, "healthy");
        input[field] = "   ".into();
        assert_eq!(
            request(&backend.router, "POST", "/telemetry", Some(input))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    let mut input = entry("A", 400.0, "healthy");
    input["typo"] = true.into();
    assert_eq!(
        request(&backend.router, "POST", "/telemetry", Some(input))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    // The customer's status field is an extensible string, not a closed enum.
    assert_eq!(
        request(
            &backend.router,
            "POST",
            "/telemetry",
            Some(entry("A", 400.0, "maintenance"))
        )
        .await
        .0,
        StatusCode::CREATED
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn bad_queries_and_missing_entries_have_json_errors() {
    let backend = Backend::new(&Config::default()).unwrap();
    for query in [
        "limit=0",
        "limit=1001",
        "limit=x",
        "limit=-1",
        "offset=-1",
        "sortBy=bogus",
        "order=up",
        "satelliteId=",
        "status=",
        "limti=2",
    ] {
        let (status, _, value) =
            request(&backend.router, "GET", &format!("/telemetry?{query}"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {value}");
        assert!(value["error"]["message"].is_string());
    }
    assert_eq!(
        request(&backend.router, "GET", "/telemetry/nope", None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        request(
            &backend.router,
            "GET",
            &format!("/telemetry/{}", uuid::Uuid::new_v4()),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&backend.router, "GET", "/missing", None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&backend.router, "PUT", "/telemetry", None).await.0,
        StatusCode::METHOD_NOT_ALLOWED
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn json_media_type_syntax_and_size_are_checked() {
    let backend = Backend::new(&Config::default()).unwrap();
    for (content_type, body, expected) in [
        ("text/plain", "{}".to_owned(), StatusCode::UNSUPPORTED_MEDIA_TYPE),
        ("application/json", "{".to_owned(), StatusCode::BAD_REQUEST),
        ("application/json", format!("{{\"satelliteId\":\"{}\"}}", "a".repeat(9000)), StatusCode::PAYLOAD_TOO_LARGE),
        ("application/json", "{\"satelliteId\":\"A\",\"timestamp\":\"2026-12-04T12:00:00Z\",\"altitude\":1e400,\"velocity\":7,\"status\":\"healthy\"}".into(), StatusCode::BAD_REQUEST),
    ] {
        let response = backend.router.clone().oneshot(Request::builder().method("POST").uri("/telemetry").header("content-type", content_type).body(Body::from(body)).unwrap()).await.unwrap();
        assert_eq!(response.status(), expected);
        assert!(response.headers()["content-type"].to_str().unwrap().starts_with("application/json"));
    }
    backend.shutdown().await;
}

#[tokio::test]
async fn capacity_is_explicit_and_does_not_evict_existing_entries() {
    let backend = Backend::new(&Config {
        max_entries: 1,
        ..Config::default()
    })
    .unwrap();
    let first = request(
        &backend.router,
        "POST",
        "/telemetry",
        Some(entry("A", 400.0, "healthy")),
    )
    .await
    .2;
    let (status, _, error) = request(
        &backend.router,
        "POST",
        "/telemetry",
        Some(entry("B", 500.0, "critical")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "store_full");
    assert_eq!(
        request(&backend.router, "GET", "/telemetry", None).await.2,
        json!([first])
    );
    request(
        &backend.router,
        "DELETE",
        &format!("/telemetry/{}", first["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(
        request(
            &backend.router,
            "POST",
            "/telemetry",
            Some(entry("B", 500.0, "critical"))
        )
        .await
        .0,
        StatusCode::CREATED
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn concurrent_creates_preserve_every_entry() {
    let backend = Backend::new(&Config::default()).unwrap();
    let mut jobs = tokio::task::JoinSet::new();
    for n in 0..64 {
        let app = backend.router.clone();
        jobs.spawn(async move {
            request(
                &app,
                "POST",
                "/telemetry",
                Some(entry("A", 400.0 + n as f64, "healthy")),
            )
            .await
        });
    }
    let mut ids = std::collections::BTreeSet::new();
    while let Some(result) = jobs.join_next().await {
        let (status, _, value) = result.unwrap();
        assert_eq!(status, StatusCode::CREATED);
        assert!(ids.insert(value["id"].as_str().unwrap().to_owned()));
    }
    assert_eq!(
        request(&backend.router, "GET", "/telemetry", None)
            .await
            .2
            .as_array()
            .unwrap()
            .len(),
        64
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn stopped_actors_return_service_unavailable() {
    let backend = Backend::new(&Config::default()).unwrap();
    let router = backend.router.clone();
    backend.shutdown().await;
    assert_eq!(
        request(&router, "GET", "/telemetry", None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn feed_is_optional_and_scene_declares_coordinate_conventions() {
    let backend = Backend::new(&Config::default()).unwrap();
    let (_, _, scene) = request(&backend.router, "GET", "/scene", None).await;
    assert_eq!(scene["origin"], "earth_center");
    assert_eq!(scene["referenceFrame"], "TEME");
    assert_eq!(scene["positionUnit"], "km");
    assert_eq!(scene["satellites"], json!([]));
    assert_eq!(scene["feed"]["mode"], "off");
    assert_eq!(
        request(&backend.router, "POST", "/satellites/25544/sample", None)
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        request(&backend.router, "POST", "/satellites/nope/sample", None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        request(&backend.router, "POST", "/satellites/0/sample", None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn csv_feed_sample_is_explicit_unknown_health_and_deletion_stays_deleted() {
    // Shift epochs only inside this synthetic test to keep it deterministic
    // across calendar dates. The shipped fixture retains its actual epochs.
    let now = chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.6f")
        .to_string();
    let csv = include_str!("fixtures/stations-20261204.csv")
        .replace("2026-12-04T13:17:03.930144", &now)
        .replace("2026-12-04T11:20:13.214688", &now);
    let path = std::env::temp_dir().join(format!("telemetry-test-{}.csv", uuid::Uuid::new_v4()));
    std::fs::write(&path, csv).unwrap();
    let backend = Backend::new(&Config {
        orbit_source: OrbitSource::CsvFile(path.clone()),
        ..Config::default()
    })
    .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let body = request(&backend.router, "GET", "/satellites", None).await.2;
            assert!(body["feed"]["lastError"].is_null(), "{body}");
            if body["satellites"].as_array().unwrap().len() == 2 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        request(&backend.router, "GET", "/telemetry", None).await.2,
        json!([])
    );
    let scene = request(&backend.router, "GET", "/scene", None).await.2;
    assert_eq!(scene["satellites"].as_array().unwrap().len(), 2);
    assert_eq!(
        request(&backend.router, "POST", "/satellites/999999/sample", None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, _, value) =
        request(&backend.router, "POST", "/satellites/25544/sample", None).await;
    assert_eq!(status, StatusCode::CREATED, "{value}");
    assert_eq!(value["status"], "unknown");
    assert_eq!(value["source"], "csv_sgp4");
    assert_eq!(value["orbit"]["referenceFrame"], "TEME");
    assert!(value["altitude"].as_f64().unwrap() > 300.0);
    assert!(value["velocity"].as_f64().unwrap() > 7.0);
    request(
        &backend.router,
        "DELETE",
        &format!("/telemetry/{}", value["id"].as_str().unwrap()),
        None,
    )
    .await;
    request(&backend.router, "GET", "/scene", None).await;
    assert_eq!(
        request(&backend.router, "GET", "/telemetry", None).await.2,
        json!([])
    );
    backend.shutdown().await;
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn configured_frontend_origin_can_make_requests() {
    let backend = Backend::new(&Config {
        frontend_origin: Some("http://localhost:5173".parse().unwrap()),
        ..Config::default()
    })
    .unwrap();
    let response = backend
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/telemetry")
                .header("origin", "http://localhost:5173")
                .header("access-control-request-method", "POST")
                .header("access-control-request-headers", "content-type")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["access-control-allow-origin"],
        "http://localhost:5173"
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn archive_mode_seeds_once_exposes_tracks_and_preserves_deletions() {
    let backend = Backend::new(&Config {
        orbit_source: OrbitSource::Demo,
        ..Config::default()
    })
    .unwrap();
    let entries = request(&backend.router, "GET", "/telemetry", None).await.2;
    assert_eq!(entries.as_array().unwrap().len(), 5);
    for entry in entries.as_array().unwrap() {
        assert_eq!(entry["status"], "unknown");
        assert_eq!(entry["source"], "demo_sgp4");
    }
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let scene = request(&backend.router, "GET", "/scene", None).await.2;
            if scene["satellites"].as_array().unwrap().len() == 5 {
                assert_eq!(scene["clockMode"], "archive");
                assert_eq!(scene["earthFixedFrame"], "PEF");
                assert!(
                    scene["timestamp"]
                        .as_str()
                        .unwrap()
                        .starts_with("2026-12-04T20:00:")
                );
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let (status, _, track) = request(
        &backend.router,
        "GET",
        "/satellites/25544/track?timestamp=2026-12-04T20:00:00Z",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{track}");
    assert_eq!(track["points"].as_array().unwrap().len(), 181);
    assert_eq!(track["referenceFrame"], "PEF");
    assert_eq!(track["points"][0]["satelliteId"], "25544");
    for (path, expected) in [
        (
            "/satellites/25544/track?timestamp=nope",
            StatusCode::BAD_REQUEST,
        ),
        ("/satellites/0/track", StatusCode::BAD_REQUEST),
        ("/satellites/999999/track", StatusCode::NOT_FOUND),
        (
            "/satellites/25544/track?timestamp=2000-01-01T00:00:00Z",
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        ("/satellites/25544/track?typo=1", StatusCode::BAD_REQUEST),
    ] {
        assert_eq!(
            request(&backend.router, "GET", path, None).await.0,
            expected
        );
    }
    let path = format!("/telemetry/{}", entries[0]["id"].as_str().unwrap());
    assert_eq!(
        request(&backend.router, "DELETE", &path, None).await.0,
        StatusCode::NO_CONTENT
    );
    request(&backend.router, "GET", "/scene", None).await;
    assert_eq!(
        request(&backend.router, "GET", "/telemetry", None)
            .await
            .2
            .as_array()
            .unwrap()
            .len(),
        4
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn serves_frontend_assets_without_hiding_api_errors() {
    let dir = std::env::temp_dir().join(format!("telemetry-web-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(
        dir.join("index.html"),
        "<!doctype html><title>Orbit</title>",
    )
    .unwrap();
    std::fs::write(dir.join("assets/app.js"), "window.orbit = true;").unwrap();
    let backend = Backend::new(&Config {
        frontend_dir: dir.clone(),
        ..Config::default()
    })
    .unwrap();
    for (path, mime) in [("/", "text/html"), ("/assets/app.js", "text/javascript")] {
        let response = backend
            .router
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with(mime)
        );
    }
    assert_eq!(
        request(&backend.router, "GET", "/telemetry/bad-id", None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        request(&backend.router, "GET", "/not-a-route", None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    backend.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
}
