//! Disposable attachment-only transport. Authority and science remain in the runtime.
#![cfg_attr(windows, windows_subsystem = "console")]
#[cfg(windows)]
mod windows {
    use rmcp::{
        model::*, service::RequestContext, ErrorData, RoleServer, ServerHandler, ServiceExt,
    };
    use serde_json::{json, Value};
    use std::{path::PathBuf, sync::Arc};
    use tournamentai_application_api::Application;
    use tournamentai_science_host::research::{schema, MAX_REPLY};
    struct Adapter {
        app: Application,
        tools: Vec<Tool>,
        permits: Arc<tokio::sync::Semaphore>,
    }
    fn failure(code: &str) -> CallToolResponse {
        CallToolResult::structured_error(json!({"code":code,"scientificCancellation":false,
            "recovery":"If acknowledgement is uncertain, look up the original operationId or replay unchanged. Never create a new ID merely because a reply was lost."})).into()
    }
    impl ServerHandler for Adapter {
        fn get_info(&self) -> ServerConfig {
            ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
                .with_server_info(Implementation::new(
                    "tournamentai-mcp",
                    env!("CARGO_PKG_VERSION"),
                ))
                .with_instructions(schema::INSTRUCTIONS)
        }
        async fn list_tools(
            &self,
            request: Option<PaginatedRequestParams>,
            _: RequestContext<RoleServer>,
        ) -> Result<ListToolsResult, ErrorData> {
            if request.and_then(|r| r.cursor).is_some() {
                return Err(ErrorData::invalid_params(
                    "Tool discovery has no continuation cursor",
                    None,
                ));
            }
            Ok(ListToolsResult::with_all_items(self.tools.clone()))
        }
        fn get_tool(&self, name: &str) -> Option<Tool> {
            self.tools.iter().find(|t| t.name == name).cloned()
        }
        async fn call_tool(
            &self,
            request: CallToolRequestParams,
            _: RequestContext<RoleServer>,
        ) -> Result<CallToolResponse, ErrorData> {
            if self.get_tool(&request.name).is_none() {
                return Ok(failure("tool_unknown"));
            }
            let Ok(_permit) = self.permits.clone().try_acquire_owned() else {
                return Ok(failure("adapter_busy"));
            };
            let args = Value::Object(request.arguments.unwrap_or_default());
            if serde_json::to_vec(&args).map_or(true, |b| b.len() > MAX_REPLY) {
                return Ok(failure("request_limit"));
            }
            let result = self.app.research(&request.name, args).await;
            Ok(match result {
                Ok(value) => {
                    let reply = CallToolResult::structured(value);
                    if serde_json::to_vec(&reply).map_or(true, |b| b.len() > 64 * 1024) {
                        failure("response_limit")
                    } else {
                        reply.into()
                    }
                }
                Err(error) => {
                    eprintln!("TournamentAI application request failed (inspect durable operation before retry).");
                    let code = if error.len() < 160
                        && error.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || b == b'_' || b == b';' || b == b' '
                        }) {
                        error.as_str()
                    } else {
                        "application_request_failed"
                    };
                    failure(code)
                }
            })
        }
    }
    pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut args = std::env::args().skip(1);
        let mut workspace = None;
        let mut connection_v2 = false;
        let mut instance = "desktop-synthetic-v1".to_string();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--connection-v2" if !connection_v2 => connection_v2 = true,
                "--workspace" if workspace.is_none() => {
                    workspace = Some(PathBuf::from(
                        args.next().ok_or("--workspace requires an absolute path")?,
                    ))
                }
                "--instance" => instance = args.next().ok_or("--instance requires a namespace")?,
                "--help" => {
                    eprintln!("tournamentai-mcp --connection-v2 --workspace ABSOLUTE_PATH [--instance NAMESPACE]");
                    return Ok(());
                }
                _ => return Err("Unknown or repeated adapter option".into()),
            }
        }
        if !connection_v2 {
            return Err("Explicit version-2 connection required; reconnect".into());
        }
        let workspace = workspace.ok_or("--workspace is required")?;
        if !workspace.is_absolute()
            || workspace
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err("Workspace must be an absolute owner-configured path".into());
        }
        let app = Application::with_workspace(&instance, workspace)?;
        let tools = schema::tools()
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<Vec<Tool>, _>>()?;
        let adapter = Adapter {
            app,
            tools,
            permits: Arc::new(tokio::sync::Semaphore::new(4)),
        };
        eprintln!("TournamentAI MCP ready (STDIO; attachment only; diagnostics on stderr).");
        let transport = rmcp::transport::async_rw::AsyncRwTransport::new(
            tokio::io::stdin(),
            tokio::io::stdout(),
        )
        .with_max_line_length(64 * 1024);
        adapter.serve(transport).await?.waiting().await?;
        eprintln!("TournamentAI MCP disconnected; runtime left untouched.");
        Ok(())
    }
}
#[cfg(windows)]
#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(e) = windows::run().await {
        eprintln!("TournamentAI MCP: {e}");
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("TournamentAI currently requires Windows; no runtime launched.");
    std::process::exit(1);
}
