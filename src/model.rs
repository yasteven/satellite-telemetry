use crate::error::{ApiError, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTelemetry {
    pub satellite_id: String,
    pub timestamp: String,
    pub altitude: f64,
    pub velocity: f64,
    pub status: String,
}

impl NewTelemetry {
    pub fn validate(self) -> Result<Reading> {
        let satellite_id = checked_text(&self.satellite_id, "satelliteId", 64)?;
        let status = checked_text(&self.status, "status", 32)?;
        let timestamp = DateTime::parse_from_rfc3339(&self.timestamp)
            .map_err(|_| ApiError::invalid("timestamp must be an ISO 8601 / RFC 3339 datetime with Z or an explicit UTC offset"))?
            .with_timezone(&Utc);
        for (name, value) in [("altitude", self.altitude), ("velocity", self.velocity)] {
            if !value.is_finite() || value <= 0.0 {
                return Err(ApiError::invalid(format!(
                    "{name} must be a finite number greater than zero"
                )));
            }
        }
        Ok(Reading {
            satellite_id,
            timestamp,
            altitude: self.altitude,
            velocity: self.velocity,
            status,
        })
    }
}

pub(crate) fn checked_text(value: &str, field: &str, max: usize) -> Result<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(ApiError::invalid(format!(
            "{field} must contain 1–{max} bytes without control characters"
        )));
    }
    Ok(value.to_owned())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub satellite_id: String,
    pub timestamp: DateTime<Utc>,
    pub altitude: f64,
    pub velocity: f64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Telemetry {
    pub id: Uuid,
    #[serde(flatten)]
    pub reading: Reading,
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orbit: Option<OrbitState>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListQuery {
    pub satellite_id: Option<String>,
    pub status: Option<String>,
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub sort_by: SortBy,
    #[serde(default)]
    pub order: SortOrder,
}

impl ListQuery {
    pub fn validate(mut self) -> Result<Self> {
        if let Some(limit) = self.limit
            && !(1..=1000).contains(&limit)
        {
            return Err(ApiError::invalid("limit must be between 1 and 1000"));
        }
        self.satellite_id = self
            .satellite_id
            .map(|v| checked_text(&v, "satelliteId", 64))
            .transpose()?;
        self.status = self
            .status
            .map(|v| checked_text(&v, "status", 32))
            .transpose()?;
        Ok(self)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortBy {
    #[default]
    Timestamp,
    Altitude,
    Velocity,
}
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    Asc,
    #[default]
    Desc,
}

pub struct Page {
    pub entries: Vec<Telemetry>,
    pub total: usize,
}

/// Explicit coordinates for the browser viewport. Never interpret
/// these Earth-centred TEME vectors as SOLS's Sun-centred ecliptic coordinates.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrbitState {
    pub satellite_id: String,
    pub name: String,
    pub timestamp: DateTime<Utc>,
    pub element_epoch: DateTime<Utc>,
    pub position_km: [f64; 3],
    pub velocity_km_s: [f64; 3],
    pub earth_fixed_position_km: [f64; 3],
    pub latitude: f64,
    pub longitude: f64,
    pub altitude: f64,
    pub velocity: f64,
    pub reference_frame: &'static str,
    pub source: &'static str,
    pub stale: bool,
}
