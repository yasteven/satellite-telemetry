pub mod cli;
pub mod http;
pub mod report;
pub mod runner;
pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;
