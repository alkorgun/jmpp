//! Reference server for JMPP. The protocol is described in the `spec` directory of the repository.

pub mod address;
pub mod app;
pub mod auth;
pub mod config;
pub mod error;
pub mod federation;
pub mod http;
pub mod hub;
pub mod limits;
pub mod router;
pub mod stanza;
pub mod store;

use std::{net::SocketAddr, sync::Arc};

use tokio::net::TcpListener;

/// Serves until `shutdown` completes.
pub async fn serve(
    app: Arc<app::App>,
    listener: TcpListener,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    app.start().await.map_err(|error| anyhow::anyhow!(error.text))?;
    let service = http::router(app).into_make_service_with_connect_info::<SocketAddr>();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let server = axum::serve(listener, service).with_graceful_shutdown(async move {
        shutdown.await;
        let _ = stop.send(());
    });
    // Streams never end by themselves, so waiting for them has to.
    let patience = async {
        if stopped.await.is_err() {
            std::future::pending::<()>().await;
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    };
    tokio::select! {
        result = async { server.await } => Ok(result?),
        () = patience => Ok(()),
    }
}
