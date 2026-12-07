use axum::http::HeaderValue;
use std::{net::SocketAddr, path::PathBuf};

#[derive(Debug, Clone, Default)]
pub enum OrbitSource {
    #[default]
    Off,
    Demo,
    Celestrak {
        group: String,
    },
    CsvFile(PathBuf),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bind: SocketAddr,
    pub max_entries: usize,
    pub orbit_source: OrbitSource,
    pub frontend_origin: Option<HeaderValue>,
    pub frontend_dir: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8080".parse().unwrap(),
            max_entries: 100_000,
            orbit_source: OrbitSource::Off,
            frontend_origin: None,
            frontend_dir: "frontend/dist".into(),
        }
    }
}

impl Config {
    pub fn from_env() -> Result<Self, Box<dyn std::error::Error>> {
        let mut config = Self::default();
        if let Ok(bind) = std::env::var("BIND_ADDR") {
            config.bind = bind.parse()?;
        }
        if let Ok(max) = std::env::var("MAX_ENTRIES") {
            config.max_entries = max.parse()?;
        }
        let feed = std::env::var("SATELLITE_FEED").unwrap_or_else(|_| "off".into());
        config.orbit_source = if let Some(file) = std::env::var_os("SATELLITE_CSV") {
            if feed != "off" {
                return Err("Choose SATELLITE_FEED or SATELLITE_CSV, not both".into());
            }
            OrbitSource::CsvFile(file.into())
        } else if feed == "off" {
            OrbitSource::Off
        } else if feed == "demo" {
            OrbitSource::Demo
        } else {
            OrbitSource::Celestrak { group: feed }
        };
        if let Some(dir) = std::env::var_os("FRONTEND_DIR") {
            config.frontend_dir = dir.into();
        }
        if let Ok(origin) = std::env::var("FRONTEND_ORIGIN") {
            let url = reqwest::Url::parse(&origin)?;
            if !matches!(url.scheme(), "http" | "https")
                || url.origin().ascii_serialization() != origin
            {
                return Err("FRONTEND_ORIGIN must be one origin such as http://localhost:5173, without a trailing slash".into());
            }
            config.frontend_origin = Some(origin.parse()?);
        }
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), Box<dyn std::error::Error>> {
        if !(1..=100_000).contains(&self.max_entries) {
            return Err("MAX_ENTRIES must be between 1 and 100000".into());
        }
        if let OrbitSource::Celestrak { group } = &self.orbit_source
            && (group.is_empty()
                || group.len() > 40
                || !group
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
        {
            return Err(
                "SATELLITE_FEED must be off or a CelesTrak group such as stations or gps-ops"
                    .into(),
            );
        }
        Ok(())
    }
}
