//! In-process MCP server exposed over the streamable HTTP transport.

use std::{env, io, net::SocketAddr};

use hyper_util::{
    rt::{TokioExecutor, TokioIo},
    server::conn::auto::Builder,
    service::TowerToHyperService,
};
use log::{info, warn};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        GetSkillRequestParams, GetSkillResult, Implementation, ListResourcesResult,
        ListSkillsResult, PaginatedRequestParams, ReadResourceDirectoryRequestParams,
        ReadResourceDirectoryResult, ReadResourceRequestParams, ReadResourceResponse,
        ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    tool_handler,
};
use tauri::{AppHandle, Manager, Runtime};
use tokio::net::TcpListener;

use super::context::Context;
use crate::handlers::mcp::MicroappsServer;

/// Default loopback address of the MCP HTTP endpoint.
pub const DEFAULT_ADDRESS: &str = "127.0.0.1:8765";

/// Environment variable that overrides the MCP listen address.
pub const ADDRESS_ENV: &str = "MICROAPPS_MCP_ADDR";

/// Starts the MCP server; binding failures are logged.
pub fn spawn<R: Runtime>(app: AppHandle<R>) {
    let address = env::var(ADDRESS_ENV).unwrap_or_else(|_| DEFAULT_ADDRESS.to_owned());

    tauri::async_runtime::spawn(async move {
        let result = serve(app.clone(), &address).await;

        app.state::<Context>().set_mcp_endpoint(None);

        if let Err(error) = result {
            warn!("MCP server stopped: {error}");
        }
    });
}

async fn serve<R: Runtime>(app: AppHandle<R>, address: &str) -> io::Result<()> {
    let listener = TcpListener::bind(address).await?;
    let local_address = listener.local_addr()?;
    let endpoint = endpoint_url(local_address);

    app.state::<Context>()
        .set_mcp_endpoint(Some(endpoint.clone()));
    info!("MCP server listening on {endpoint}");

    let mcp = StreamableHttpService::new(
        move || Ok(MicroappsServer::new(app.clone())),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default().enforce_origin_validation(),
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

#[tool_handler(
    name = "microapps",
    version = "0.1.0",
    instructions = "Manage self-contained micro apps stored by the microapps \
                    runtime. Discover skills with `list_skills` and load one \
                    with `load_skill` when your client cannot load skills \
                    natively. Load the `building-micro-apps` skill before \
                    creating or editing an app."
)]
impl<R: Runtime> ServerHandler for MicroappsServer<R> {
    fn get_info(&self) -> ServerConfig {
        let has_skills = self
            .context()
            .is_ok_and(|context| context.skills().catalog().is_some());
        let capabilities = if has_skills {
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_skills_with_directory_read()
                .build()
        } else {
            ServerCapabilities::builder().enable_tools().build()
        };

        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("microapps", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Manage self-contained micro apps stored by the microapps runtime. \
                 Discover skills with `list_skills` and load one with `load_skill` \
                 when your client cannot load skills natively. Load the \
                 `building-micro-apps` skill before creating or editing an app.",
            )
    }

    async fn list_skills(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListSkillsResult, ErrorData> {
        let context = self.context().map_err(internal)?;
        let catalog = context
            .skills()
            .catalog()
            .ok_or_else(|| internal("skills are unavailable".to_owned()))?;

        Ok(catalog.list_skills())
    }

    async fn get_skill(
        &self,
        request: GetSkillRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetSkillResult, ErrorData> {
        let context = self.context().map_err(internal)?;
        let catalog = context
            .skills()
            .catalog()
            .ok_or_else(|| internal("skills are unavailable".to_owned()))?;

        catalog.get_skill(&request.uri)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let context = self.context().map_err(internal)?;
        let catalog = context
            .skills()
            .catalog()
            .ok_or_else(|| internal("skills are unavailable".to_owned()))?;

        Ok(ListResourcesResult::with_all_items(catalog.resources()))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let context = self.context().map_err(internal)?;
        let catalog = context
            .skills()
            .catalog()
            .ok_or_else(|| internal("skills are unavailable".to_owned()))?;

        catalog
            .read_resource(&request.uri)
            .map(Into::into)
            .ok_or_else(|| ErrorData::resource_not_found(request.uri, None))
    }

    async fn read_resource_directory(
        &self,
        request: ReadResourceDirectoryRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceDirectoryResult, ErrorData> {
        let context = self.context().map_err(internal)?;
        let catalog = context
            .skills()
            .catalog()
            .ok_or_else(|| internal("skills are unavailable".to_owned()))?;

        catalog.read_resource_directory(&request.uri)
    }
}

/// Converts a service error into an MCP internal error.
fn internal(message: String) -> ErrorData {
    ErrorData::internal_error(message, None)
}

/// Builds the client URL, mapping unspecified addresses to loopback.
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
}
