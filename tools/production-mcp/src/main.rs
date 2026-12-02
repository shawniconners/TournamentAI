//! Disposable attachment-only transport. Authority and science remain in the runtime.
#![cfg_attr(windows, windows_subsystem = "console")]
#[cfg(windows)]
mod windows {
    use rmcp::{
        model::*, service::RequestContext, ErrorData, RoleServer, ServerHandler, ServiceExt,
    };
    use serde_json::{json, Value};
    use std::{path::PathBuf, sync::Arc};
    use tournamentai_application_api::{Application, ResearchPermissions};
    use tournamentai_science_host::research::{schema, MAX_REPLY};
    struct Adapter {
        app: Application,
        operate: bool,
        artifacts: bool,
        practice: bool,
        evaluation_results: bool,
        remote_acquisition: bool,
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
                return Ok(failure("tool_not_authorized"));
            }
            let Ok(_permit) = self.permits.clone().try_acquire_owned() else {
                return Ok(failure("adapter_busy"));
            };
            let args = Value::Object(request.arguments.unwrap_or_default());
            if serde_json::to_vec(&args).map_or(true, |b| b.len() > MAX_REPLY) {
                return Ok(failure("request_limit"));
            }
            let result = self
                .app
                .research_with_permissions(
                    ResearchPermissions {
                        operate: self.operate,
                        artifacts: self.artifacts,
                        practice: self.practice,
                        evaluation_results: self.evaluation_results,
                        remote_acquisition: self.remote_acquisition,
                    },
                    &request.name,
                    args,
                )
                .await;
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
        let mut instance = "desktop-synthetic-v1".to_string();
        let mut operate = false;
        let mut artifacts = false;
        let mut practice = false;
        let mut evaluation_results = false;
        let mut remote_acquisition = false;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--workspace" if workspace.is_none() => {
                    workspace = Some(PathBuf::from(
                        args.next().ok_or("--workspace requires an absolute path")?,
                    ))
                }
                "--instance" => instance = args.next().ok_or("--instance requires a namespace")?,
                "--operate" if !operate => operate = true,
                "--artifacts" if !artifacts => artifacts = true,
                "--practice-data" if !practice => practice = true,
                "--evaluation-results" if !evaluation_results => evaluation_results = true,
                "--remote-acquisition" if !remote_acquisition => remote_acquisition = true,
                "--help" => {
                    eprintln!("tournamentai-mcp --workspace ABSOLUTE_PATH [--instance NAMESPACE] [--operate] [--artifacts] [--practice-data] [--evaluation-results] [--remote-acquisition]\nAttachment only. Observe permission is the default. Practice disclosure and remote acquisition are separate permissions. Runtime launch, source grants, credentials and authority management are owner CLI operations.");
                    return Ok(());
                }
                _ => return Err("Unknown or repeated adapter option".into()),
            }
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
        let tools = schema::tools(operate, artifacts)
            .into_iter()
            .filter(|tool| {
                remote_acquisition
                    || !matches!(
                        tool["name"].as_str(),
                        Some(
                            "tournamentai_acquisition_submit" | "tournamentai_acquisition_control"
                        )
                    )
            })
            .map(serde_json::from_value)
            .collect::<Result<Vec<Tool>, _>>()?;
        let adapter = Adapter {
            app,
            operate,
            artifacts,
            practice,
            evaluation_results,
            remote_acquisition,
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
