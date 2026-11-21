//! In-process MCP server exposed over the streamable HTTP transport.
//!
//! The server runs on Tauri's async runtime alongside the desktop app, so MCP
//! clients share the app's data store and Tauri-managed state. It binds to
//! loopback by default and serves the tools defined in
//! [`crate::handlers::mcp`].

use std::{env, io, net::SocketAddr, sync::RwLock};

use hyper_util::{
    rt::{TokioExecutor, TokioIo},
    server::conn::auto::Builder,
    service::TowerToHyperService,
};
use log::{info, warn};
use rmcp::transport::streamable_http_server::{
    StreamableHttpService, session::local::LocalSessionManager,
};
use tauri::{AppHandle, Manager, Runtime};
use tokio::net::TcpListener;

use crate::handlers::mcp::MicroappsServer;

/// Default loopback address of the MCP HTTP endpoint.
pub const DEFAULT_ADDRESS: &str = "127.0.0.1:8765";

/// Environment variable that overrides the MCP listen address.
pub const ADDRESS_ENV: &str = "MICROAPPS_MCP_ADDR";

/// URL of the running MCP endpoint, shared with the host UI.
///
/// The URL is `None` until the listener binds and becomes `None` again if the
/// server stops, so the host UI never advertises an endpoint that is down.
#[derive(Default)]
pub struct McpEndpoint {
    url: RwLock<Option<String>>,
}

impl McpEndpoint {
    fn set(&self, url: Option<String>) {
        *self.url.write().expect("MCP endpoint lock poisoned") = url;
    }

    /// Returns the endpoint URL, or `None` when the server is not listening.
    pub fn url(&self) -> Option<String> {
        self.url.read().expect("MCP endpoint lock poisoned").clone()
    }
}

/// Starts the MCP server on a background task.
///
/// Binding failures are logged instead of aborting startup, so the desktop app
/// keeps working when the configured port is already in use.
pub fn spawn<R: Runtime>(app: AppHandle<R>) {
    let address = env::var(ADDRESS_ENV).unwrap_or_else(|_| DEFAULT_ADDRESS.to_owned());

    tauri::async_runtime::spawn(async move {
        let result = serve(app.clone(), &address).await;

        app.state::<McpEndpoint>().set(None);

        if let Err(error) = result {
            warn!("MCP server stopped: {error}");
        }
    });
}

async fn serve<R: Runtime>(app: AppHandle<R>, address: &str) -> io::Result<()> {
    let listener = TcpListener::bind(address).await?;
    let local_address = listener.local_addr()?;
    let endpoint = endpoint_url(local_address);

    app.state::<McpEndpoint>().set(Some(endpoint.clone()));
    info!("MCP server listening on {endpoint}");

    let mcp = StreamableHttpService::new(
        move || Ok(MicroappsServer::new(app.clone())),
        LocalSessionManager::default().into(),
        Default::default(),
    );
    let http = TowerToHyperService::new(mcp);

    loop {
        let (stream, _) = listener.accept().await?;
        let io = TokioIo::new(stream);
        let http = http.clone();

        tauri::async_runtime::spawn(async move {
            if let Err(error) = Builder::new(TokioExecutor::default())
                .serve_connection(io, http)
                .await
            {
                warn!("MCP connection failed: {error}");
            }
        });
    }
}

/// Builds the client-facing URL for a bound listener address.
///
/// Unspecified addresses such as `0.0.0.0` are not dialable, so they map to
/// loopback for clients running on the same machine.
fn endpoint_url(address: SocketAddr) -> String {
    if address.ip().is_unspecified() {
        let host = if address.is_ipv6() {
            "[::1]"
        } else {
            "127.0.0.1"
        };
        format!("http://{host}:{}/mcp", address.port())
    } else {
        format!("http://{address}/mcp")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_endpoint_for_bound_addresses() {
        assert_eq!(
            endpoint_url("127.0.0.1:8765".parse().unwrap()),
            "http://127.0.0.1:8765/mcp"
        );
        assert_eq!(
            endpoint_url("[::1]:8765".parse().unwrap()),
            "http://[::1]:8765/mcp"
        );
    }

    #[test]
    fn maps_unspecified_addresses_to_loopback() {
        assert_eq!(
            endpoint_url("0.0.0.0:9000".parse().unwrap()),
            "http://127.0.0.1:9000/mcp"
        );
        assert_eq!(
            endpoint_url("[::]:9000".parse().unwrap()),
            "http://[::1]:9000/mcp"
        );
    }

    #[test]
    fn publishes_the_endpoint_while_the_server_is_running() {
        let endpoint = McpEndpoint::default();
        assert_eq!(endpoint.url(), None);

        endpoint.set(Some("http://127.0.0.1:8765/mcp".to_owned()));
        assert_eq!(endpoint.url().as_deref(), Some("http://127.0.0.1:8765/mcp"));

        endpoint.set(None);
        assert_eq!(endpoint.url(), None);
    }
}
