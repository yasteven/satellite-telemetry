use crate::{
    api::{self, AppState},
    config::Config,
    orbits::OrbitActor,
    store::TelemetryActor,
};
use axum::Router;
use std::{
    future::{Future, IntoFuture},
    time::Duration,
};
use tokio::{net::TcpListener, sync::oneshot, task::JoinSet};

pub struct Backend {
    pub router: Router,
    tasks: JoinSet<()>,
    stops: Vec<oneshot::Sender<()>>,
}

impl Backend {
    pub fn new(config: &Config) -> Result<Self, Box<dyn std::error::Error>> {
        config.validate()?;
        let (store, store_stop, mut store_actor) = TelemetryActor::new(config.max_entries);
        if matches!(config.orbit_source, crate::config::OrbitSource::Demo) {
            store_actor.seed(crate::orbits::demo_samples()?);
        }
        let (orbits, orbit_stop, orbit_actor) = OrbitActor::new(config.orbit_source.clone())?;
        let router = api::router(
            AppState { store, orbits },
            config.frontend_origin.clone(),
            &config.frontend_dir,
        );
        let mut tasks = JoinSet::new();
        tasks.spawn(store_actor.run());
        tasks.spawn(orbit_actor.run());
        Ok(Self {
            router,
            tasks,
            stops: vec![store_stop, orbit_stop],
        })
    }

    pub async fn shutdown(mut self) {
        for stop in self.stops.drain(..) {
            let _ = stop.send(());
        }
        while let Some(result) = self.tasks.join_next().await {
            if let Err(error) = result {
                tracing::error!(%error, "Actor failed during shutdown");
            }
        }
    }

    pub async fn serve(
        mut self,
        listener: TcpListener,
        shutdown: impl Future<Output = ()>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let (stop_tx, stop_rx) = oneshot::channel();
        let server = axum::serve(listener, self.router.clone()).with_graceful_shutdown(async {
            let _ = stop_rx.await;
        });
        let mut server = tokio::spawn(server.into_future());
        let (result, http_observed): (Result<(), String>, bool) = tokio::select! {
            result = &mut server => (match result {
                Ok(result) => result.map_err(|e| e.to_string()),
                Err(error) => Err(error.to_string()),
            }, true),
            result = self.tasks.join_next() => (Err(format!("An owned actor stopped unexpectedly: {result:?}")), false),
            _ = shutdown => (Ok(()), false),
        };
        // Stop accepting requests first. Keep actors alive while existing HTTP
        // requests finish, then stop actors and observe all their completions.
        let _ = stop_tx.send(());
        if !http_observed {
            match tokio::time::timeout(Duration::from_secs(6), &mut server).await {
                Ok(Ok(Ok(()))) => {}
                Ok(other) => tracing::warn!(?other, "HTTP server stopped with an error"),
                Err(_) => {
                    server.abort();
                    let _ = server.await;
                }
            }
        }
        self.shutdown().await;
        result.map_err(Into::into)
    }
}
