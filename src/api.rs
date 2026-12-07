use crate::{
    error::{ApiError, Result},
    manual_orbit::ManualOrbit,
    model::{ListQuery, NewTelemetry, Telemetry, checked_text},
    orbits::{OrbitHandle, OrbitTrack, SatelliteList, SceneFrame},
    store::StoreHandle,
};
use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub store: StoreHandle,
    pub orbits: OrbitHandle,
}

pub fn router(
    state: AppState,
    frontend_origin: Option<HeaderValue>,
    frontend_dir: &std::path::Path,
) -> Router {
    let mut app = Router::new()
        .route("/health", get(health))
        .route("/telemetry", get(list).post(create))
        .route("/telemetry/{id}", get(get_one).delete(delete).put(update))
        .route("/satellites", get(satellites))
        .route("/satellites/{id}/sample", post(sample))
        .route("/satellites/{id}/track", get(track))
        .route(
            "/manual-orbits/{id}",
            get(manual_orbit).put(put_manual_orbit),
        )
        .route("/manual-orbits/{id}/track", get(manual_track))
        .route("/manual-orbits/{id}/sample", post(manual_sample))
        .route("/scene", get(scene))
        .route_service("/", ServeFile::new(frontend_dir.join("index.html")))
        .nest_service("/assets", ServeDir::new(frontend_dir.join("assets")))
        .fallback(|| async { ApiError::missing("Route not found") })
        .method_not_allowed_fallback(|| async {
            ApiError::new(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "HTTP method not supported by this route",
            )
        })
        .layer(DefaultBodyLimit::max(8192))
        .layer(TraceLayer::new_for_http())
        .with_state(state);
    if let Some(origin) = frontend_origin {
        app = app.layer(
            CorsLayer::new()
                .allow_origin(origin)
                .allow_methods([Method::GET, Method::POST, Method::DELETE, Method::PUT])
                .allow_headers([header::CONTENT_TYPE])
                .expose_headers([
                    header::LOCATION,
                    header::HeaderName::from_static("x-total-count"),
                ]),
        );
    }
    app
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrackQuery {
    timestamp: Option<chrono::DateTime<chrono::Utc>>,
}

async fn track(
    State(state): State<AppState>,
    path: std::result::Result<Path<String>, PathRejection>,
    query: std::result::Result<Query<TrackQuery>, QueryRejection>,
) -> Result<Json<OrbitTrack>> {
    let Path(id) = path.map_err(|e| ApiError::invalid(e.body_text()))?;
    let id: u64 = id
        .parse()
        .map_err(|_| ApiError::invalid("Satellite id must be a positive NORAD catalog number"))?;
    if id == 0 {
        return Err(ApiError::invalid("Satellite id must be positive"));
    }
    let Query(query) = query.map_err(|e| ApiError::invalid(e.body_text()))?;
    Ok(Json(
        state.orbits.track(id.to_string(), query.timestamp).await?,
    ))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Health {
    status: &'static str,
    telemetry_entries: usize,
    max_entries: usize,
}

async fn health(State(state): State<AppState>) -> Result<Json<Health>> {
    Ok(Json(Health {
        status: "ok",
        telemetry_entries: state.store.count().await?,
        max_entries: state.store.max_entries,
    }))
}

async fn list(
    State(state): State<AppState>,
    query: std::result::Result<Query<ListQuery>, QueryRejection>,
) -> Result<(HeaderMap, Json<Vec<Telemetry>>)> {
    let Query(query) = query.map_err(|e| ApiError::invalid(e.body_text()))?;
    let page = state.store.list(query.validate()?).await?;
    let mut headers = HeaderMap::new();
    headers.insert("x-total-count", page.total.into());
    Ok((headers, Json(page.entries)))
}

fn path_id(path: std::result::Result<Path<String>, PathRejection>) -> Result<Uuid> {
    let Path(id) = path.map_err(|e| ApiError::invalid(e.body_text()))?;
    id.parse()
        .map_err(|_| ApiError::invalid("Entry id must be a UUID"))
}

fn created(entry: Telemetry) -> (StatusCode, HeaderMap, Json<Telemetry>) {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::LOCATION,
        format!("/telemetry/{}", entry.id)
            .parse()
            .expect("UUID is a valid header value"),
    );
    (StatusCode::CREATED, headers, Json(entry))
}

async fn create(
    State(state): State<AppState>,
    body: std::result::Result<Json<NewTelemetry>, JsonRejection>,
) -> Result<(StatusCode, HeaderMap, Json<Telemetry>)> {
    let Json(input) = body.map_err(|e| {
        let status = match e.status() {
            StatusCode::UNSUPPORTED_MEDIA_TYPE => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            StatusCode::PAYLOAD_TOO_LARGE => StatusCode::PAYLOAD_TOO_LARGE,
            _ => StatusCode::BAD_REQUEST,
        };
        ApiError::new(status, "invalid_request", e.body_text())
    })?;
    Ok(created(state.store.insert(input.validate()?, None).await?))
}

async fn get_one(
    State(state): State<AppState>,
    path: std::result::Result<Path<String>, PathRejection>,
) -> Result<Json<Telemetry>> {
    Ok(Json(state.store.get(path_id(path)?).await?))
}

async fn delete(
    State(state): State<AppState>,
    path: std::result::Result<Path<String>, PathRejection>,
) -> Result<StatusCode> {
    state.store.delete(path_id(path)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn satellites(State(state): State<AppState>) -> Result<Json<SatelliteList>> {
    Ok(Json(state.orbits.list().await?))
}
async fn scene(State(state): State<AppState>) -> Result<Json<SceneFrame>> {
    Ok(Json(state.orbits.scene().await?))
}

async fn sample(
    State(state): State<AppState>,
    path: std::result::Result<Path<String>, PathRejection>,
) -> Result<(StatusCode, HeaderMap, Json<Telemetry>)> {
    let Path(id) = path.map_err(|e| ApiError::invalid(e.body_text()))?;
    let id: u64 = id
        .parse()
        .map_err(|_| ApiError::invalid("Satellite id must be a positive NORAD catalog number"))?;
    if id == 0 {
        return Err(ApiError::invalid(
            "Satellite id must be a positive NORAD catalog number",
        ));
    }
    // Request/reply awaits belong to this short-lived HTTP edge, not to either
    // actor. A stalled provider cannot hold the telemetry actor's mailbox.
    let orbit = state.orbits.sample(id.to_string()).await?;
    let reading = NewTelemetry {
        satellite_id: orbit.satellite_id.clone(),
        timestamp: orbit.timestamp.to_rfc3339(),
        altitude: orbit.altitude,
        velocity: orbit.velocity,
        status: "unknown".into(),
    }
    .validate()?;
    Ok(created(state.store.insert(reading, Some(orbit)).await?))
}

async fn update(
    State(state): State<AppState>,
    path: std::result::Result<Path<String>, PathRejection>,
    body: std::result::Result<Json<NewTelemetry>, JsonRejection>,
) -> Result<Json<Telemetry>> {
    let Json(input) = body.map_err(|e| {
        ApiError::new(
            if e.status() == StatusCode::UNPROCESSABLE_ENTITY {
                StatusCode::BAD_REQUEST
            } else {
                e.status()
            },
            "invalid_request",
            e.body_text(),
        )
    })?;
    Ok(Json(
        state
            .store
            .update(path_id(path)?, input.validate()?)
            .await?,
    ))
}
async fn manual_orbit(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ManualOrbit>> {
    Ok(Json(
        state
            .orbits
            .manual(checked_text(&id, "satelliteId", 64)?)
            .await?,
    ))
}
async fn put_manual_orbit(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: std::result::Result<Json<ManualOrbit>, JsonRejection>,
) -> Result<Json<ManualOrbit>> {
    let Json(input) = body.map_err(|e| {
        ApiError::new(
            if e.status() == StatusCode::UNPROCESSABLE_ENTITY {
                StatusCode::BAD_REQUEST
            } else {
                e.status()
            },
            "invalid_request",
            e.body_text(),
        )
    })?;
    Ok(Json(
        state
            .orbits
            .put_manual(checked_text(&id, "satelliteId", 64)?, input)
            .await?,
    ))
}
async fn manual_track(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: std::result::Result<Query<TrackQuery>, QueryRejection>,
) -> Result<Json<OrbitTrack>> {
    let Query(query) = query.map_err(|e| ApiError::invalid(e.body_text()))?;
    state.orbits.manual(id.clone()).await?;
    Ok(Json(state.orbits.track(id, query.timestamp).await?))
}
async fn manual_sample(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, HeaderMap, Json<Telemetry>)> {
    state.orbits.manual(id.clone()).await?;
    let orbit = state.orbits.sample(id).await?;
    let reading = NewTelemetry {
        satellite_id: orbit.satellite_id.clone(),
        timestamp: orbit.timestamp.to_rfc3339(),
        altitude: orbit.altitude,
        velocity: orbit.velocity,
        status: "unknown".into(),
    }
    .validate()?;
    Ok(created(state.store.insert(reading, Some(orbit)).await?))
}
