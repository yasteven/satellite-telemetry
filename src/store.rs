use crate::{
    error::{ApiError, Result},
    model::{ListQuery, OrbitState, Page, Reading, SortBy, SortOrder, Telemetry},
};
use std::{collections::BTreeMap, time::Duration};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

const MAILBOX_CAPACITY: usize = 128;
const REPLY_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) enum Command {
    List(ListQuery, oneshot::Sender<Page>),
    Get(Uuid, oneshot::Sender<Result<Telemetry>>),
    Insert(
        Reading,
        Option<Box<OrbitState>>,
        oneshot::Sender<Result<Telemetry>>,
    ),
    Delete(Uuid, oneshot::Sender<Result<()>>),
    Count(oneshot::Sender<usize>),
    Update(Uuid, Reading, oneshot::Sender<Result<Telemetry>>),
}

#[derive(Clone)]
pub struct StoreHandle {
    tx: mpsc::Sender<Command>,
    pub max_entries: usize,
}

// Waiting belongs to the HTTP boundary. Actor handlers below are synchronous;
// oneshot replies never wait for a client or for another mailbox's capacity.
async fn reply<T>(rx: oneshot::Receiver<T>) -> Result<T> {
    tokio::time::timeout(REPLY_TIMEOUT, rx)
        .await
        .map_err(|_| ApiError::unavailable("Telemetry response timed out"))?
        .map_err(|_| ApiError::unavailable("Telemetry actor stopped"))
}

impl StoreHandle {
    fn send(&self, message: Command) -> Result<()> {
        self.tx
            .try_send(message)
            .map_err(|_| ApiError::unavailable("Telemetry mailbox is full or stopped; retry later"))
    }
    pub async fn list(&self, query: ListQuery) -> Result<Page> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::List(query, tx))?;
        reply(rx).await
    }
    pub async fn get(&self, id: Uuid) -> Result<Telemetry> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::Get(id, tx))?;
        reply(rx).await?
    }
    pub async fn insert(&self, reading: Reading, orbit: Option<OrbitState>) -> Result<Telemetry> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::Insert(reading, orbit.map(Box::new), tx))?;
        reply(rx).await?
    }
    pub async fn delete(&self, id: Uuid) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::Delete(id, tx))?;
        reply(rx).await?
    }
    pub async fn update(&self, id: Uuid, reading: Reading) -> Result<Telemetry> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::Update(id, reading, tx))?;
        reply(rx).await?
    }
    pub async fn count(&self) -> Result<usize> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::Count(tx))?;
        reply(rx).await
    }
}

pub struct TelemetryActor {
    entries: BTreeMap<Uuid, Telemetry>,
    rx: mpsc::Receiver<Command>,
    stop: oneshot::Receiver<()>,
    max_entries: usize,
}

impl TelemetryActor {
    /// Demo bootstrap runs once before the actor starts. Normal and live modes
    /// remain empty; deletions are never undone by a timer or page reload.
    pub fn seed(&mut self, samples: Vec<OrbitState>) {
        for orbit in samples.into_iter().take(self.max_entries) {
            let reading = Reading {
                satellite_id: orbit.satellite_id.clone(),
                timestamp: orbit.timestamp,
                altitude: orbit.altitude,
                velocity: orbit.velocity,
                status: "unknown".into(),
            };
            let entry = Telemetry {
                id: Uuid::new_v4(),
                reading,
                source: orbit.source,
                orbit: Some(orbit),
            };
            self.entries.insert(entry.id, entry);
        }
    }
    pub fn new(max_entries: usize) -> (StoreHandle, oneshot::Sender<()>, Self) {
        let (tx, rx) = mpsc::channel(MAILBOX_CAPACITY);
        let (stop_tx, stop) = oneshot::channel();
        (
            StoreHandle { tx, max_entries },
            stop_tx,
            Self {
                entries: BTreeMap::new(),
                rx,
                stop,
                max_entries,
            },
        )
    }

    pub async fn run(mut self) {
        loop {
            tokio::select! {
                _ = &mut self.stop => break,
                command = self.rx.recv() => match command {
                    Some(command) => self.handle(command),
                    None => break,
                },
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::List(query, tx) => {
                let _ = tx.send(self.list(query));
            }
            Command::Get(id, tx) => {
                let _ = tx.send(
                    self.entries
                        .get(&id)
                        .cloned()
                        .ok_or_else(|| ApiError::missing("Telemetry entry not found")),
                );
            }
            Command::Update(id, reading, tx) => {
                if tx.is_closed() {
                    return;
                }
                let result = match self.entries.get_mut(&id) {
                    None => Err(ApiError::missing("Telemetry entry not found")),
                    Some(entry)
                        if entry.source != "manual"
                            || entry.reading.satellite_id != reading.satellite_id =>
                    {
                        Err(ApiError::new(
                            axum::http::StatusCode::CONFLICT,
                            "immutable_reading",
                            "Only manual readings can be edited; satellite ID cannot change",
                        ))
                    }
                    Some(entry) => {
                        entry.reading = reading;
                        Ok(entry.clone())
                    }
                };
                let _ = tx.send(result);
            }
            Command::Count(tx) => {
                let _ = tx.send(self.entries.len());
            }
            Command::Insert(reading, orbit, tx) => {
                // A request cancelled before dispatch should not consume capacity.
                if tx.is_closed() {
                    return;
                }
                let result = if self.entries.len() >= self.max_entries {
                    Err(ApiError::new(
                        axum::http::StatusCode::CONFLICT,
                        "store_full",
                        "Runtime store is full; delete entries before adding more",
                    ))
                } else {
                    let entry = Telemetry {
                        id: Uuid::new_v4(),
                        reading,
                        source: orbit.as_ref().map_or("manual", |o| o.source),
                        orbit: orbit.map(|state| *state),
                    };
                    self.entries.insert(entry.id, entry.clone());
                    Ok(entry)
                };
                let _ = tx.send(result);
            }
            Command::Delete(id, tx) => {
                if tx.is_closed() {
                    return;
                }
                let _ = tx.send(
                    self.entries
                        .remove(&id)
                        .map(|_| ())
                        .ok_or_else(|| ApiError::missing("Telemetry entry not found")),
                );
            }
        }
    }

    fn list(&self, query: ListQuery) -> Page {
        let mut entries: Vec<_> = self
            .entries
            .values()
            .filter(|entry| {
                query
                    .satellite_id
                    .as_ref()
                    .is_none_or(|id| *id == entry.reading.satellite_id)
                    && query
                        .status
                        .as_ref()
                        .is_none_or(|status| *status == entry.reading.status)
            })
            .collect();
        entries.sort_by(|a, b| {
            let order = match query.sort_by {
                SortBy::Timestamp => a.reading.timestamp.cmp(&b.reading.timestamp),
                SortBy::Altitude => a.reading.altitude.total_cmp(&b.reading.altitude),
                SortBy::Velocity => a.reading.velocity.total_cmp(&b.reading.velocity),
            };
            let order = match query.order {
                SortOrder::Asc => order,
                SortOrder::Desc => order.reverse(),
            };
            order.then_with(|| a.id.cmp(&b.id))
        });
        let total = entries.len();
        let entries = entries
            .into_iter()
            .skip(query.offset)
            .take(query.limit.unwrap_or(total))
            .cloned()
            .collect();
        Page { entries, total }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn full_mailbox_reports_overload_without_waiting() {
        let (handle, _stop, _actor) = TelemetryActor::new(100);
        let mut replies = Vec::new();
        for _ in 0..MAILBOX_CAPACITY {
            let (tx, rx) = oneshot::channel();
            handle.send(Command::Count(tx)).unwrap();
            replies.push(rx);
        }
        let error = tokio::time::timeout(Duration::from_millis(200), handle.count())
            .await
            .unwrap()
            .unwrap_err();
        assert_eq!(error.status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    }
}
