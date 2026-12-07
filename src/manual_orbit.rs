//! User-authored mean elements use the existing SGP4 path. No new simulator.
use crate::{
    error::{ApiError, Result},
    model::checked_text,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManualOrbit {
    pub name: String,
    pub epoch: DateTime<Utc>,
    pub inclination: f64,
    pub ascending_node: f64,
    pub eccentricity: f64,
    pub argument_of_perigee: f64,
    pub mean_anomaly: f64,
    pub mean_motion: f64,
}

impl ManualOrbit {
    pub fn validate(mut self) -> Result<Self> {
        self.name = checked_text(&self.name, "name", 64)?;
        for (name, value, min, max, exclusive) in [
            ("inclination", self.inclination, 0., 180., false),
            ("ascendingNode", self.ascending_node, 0., 360., true),
            ("eccentricity", self.eccentricity, 0., 1., true),
            (
                "argumentOfPerigee",
                self.argument_of_perigee,
                0.,
                360.,
                true,
            ),
            ("meanAnomaly", self.mean_anomaly, 0., 360., true),
            ("meanMotion", self.mean_motion, 0.5, 18., false),
        ] {
            if !value.is_finite() || value < min || value > max || (exclusive && value == max) {
                return Err(ApiError::invalid(format!(
                    "{name} is outside its allowed range"
                )));
            }
        }
        // Conservative perigee bound prevents an orbit passing through Earth.
        let radius =
            (398600.5 / (self.mean_motion * std::f64::consts::TAU / 86400.).powi(2)).cbrt();
        if radius * (1. - self.eccentricity) <= 6378.137 {
            return Err(ApiError::invalid(
                "Orbit perigee must be above Earth's surface",
            ));
        }
        Ok(self)
    }

    pub fn elements(&self) -> Result<sgp4::Elements> {
        // Zero drag is an explicit assumption for manually authored mean elements.
        // NORAD 0 is internal only; API and scene retain the user's satellite ID.
        serde_json::from_value(serde_json::json!({
            "OBJECT_NAME": self.name, "OBJECT_ID": "", "NORAD_CAT_ID": 0,
            "EPOCH": self.epoch.format("%Y-%m-%dT%H:%M:%S%.6f").to_string(),
            "MEAN_MOTION": self.mean_motion, "ECCENTRICITY": self.eccentricity,
            "INCLINATION": self.inclination, "RA_OF_ASC_NODE": self.ascending_node,
            "ARG_OF_PERICENTER": self.argument_of_perigee, "MEAN_ANOMALY": self.mean_anomaly,
            "EPHEMERIS_TYPE": 0, "CLASSIFICATION_TYPE": "U", "ELEMENT_SET_NO": 1,
            "REV_AT_EPOCH": 0, "BSTAR": 0., "MEAN_MOTION_DOT": 0., "MEAN_MOTION_DDOT": 0.
        }))
        .map_err(|e| ApiError::invalid(format!("Invalid mean elements: {e}")))
    }
}
