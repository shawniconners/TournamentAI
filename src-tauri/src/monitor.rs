use serde_json::Value;
use std::path::PathBuf;
use tournamentai_application_api::Application;
pub struct Monitor(
    pub Result<Application, String>,
    pub Result<Application, String>,
);
impl Default for Monitor {
    fn default() -> Self {
        Self(
            Application::desktop(),
            (|| {
                let namespace = std::env::var("TOURNAMENTAI_SCIENCE_TEST_INSTANCE")
                    .unwrap_or_else(|_| "desktop-synthetic-v1".into());
                if namespace != "desktop-synthetic-v1" && !namespace.starts_with("desktop-test-") {
                    return Err("Invalid monitor namespace".into());
                }
                let root = crate::installation::workspace()?;
                Application::with_workspace(&namespace, root)
            })(),
        )
    }
}
fn allowed(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("Owner commands require the main monitor window".into())
    }
}
#[tauri::command]
pub async fn monitor_observe(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Monitor>,
    offset: Option<usize>,
) -> Result<Option<Value>, String> {
    allowed(&window)?;
    state
        .0
        .as_ref()
        .map_err(Clone::clone)?
        .monitor_observe(offset.unwrap_or(0))
        .await
}
#[tauri::command]
pub async fn monitor_control(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Monitor>,
    request: tournamentai_science_desktop_client::monitor::Control,
) -> Result<Value, String> {
    allowed(&window)?;
    state
        .0
        .as_ref()
        .map_err(Clone::clone)?
        .monitor_control(request)
        .await
}
fn host() -> Result<PathBuf, String> {
    if cfg!(debug_assertions) {
        tournamentai_application_api::runtime::development_host(
            tournamentai_application_api::runtime::Mode::Release,
        )
    } else {
        tournamentai_application_api::runtime::resolve(
            tournamentai_application_api::runtime::Mode::Release,
        )
    }
}
#[tauri::command]
pub async fn monitor_launch(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Monitor>,
) -> Result<(), String> {
    allowed(&window)?;
    state
        .1
        .as_ref()
        .map_err(Clone::clone)?
        .launch_resident(&host()?, "release")
        .await?;
    crate::background::ensure()?;
    Ok(())
}
#[tauri::command]
pub async fn monitor_installation(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Monitor>,
    request: crate::installation::Action,
) -> Result<Value, String> {
    allowed(&window)?;
    let client = state.0.as_ref().map_err(Clone::clone)?;
    // The initial UI poll can briefly occupy the pipe's connection instance.
    // This owner action runs once, not on the normal observation cadence.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    let observed = loop {
        match client.monitor_observe(0).await {
            Ok(v) => break v,
            Err(e) => {
                if tokio::time::Instant::now() >= deadline {
                    return Err(e);
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }
    };
    let workspace = observed
        .and_then(|v| v["workspacePath"].as_str().map(PathBuf::from))
        .map_or_else(crate::installation::workspace, Ok)?;
    if let crate::installation::Action::Startup { enabled } = request {
        crate::installation::startup_set_for(enabled, workspace.clone())?;
    }
    let result = crate::installation::connection(workspace)?;
    if matches!(request, crate::installation::Action::CopyConnection) {
        crate::installation::copy(
            result["config"]
                .as_str()
                .ok_or("Connection configuration unavailable")?,
        )?;
    }
    Ok(result)
}
#[tauri::command]
pub fn monitor_owner_tools(window: tauri::WebviewWindow) -> Result<Value, String> {
    allowed(&window)?;
    let exe = host()?;
    Ok(
        serde_json::json!({"cli":exe.with_file_name("tournamentai-science-cli.exe"),"commands":["authority","preparation-owner","evaluation-owner","acquisition-owner","acquisition-credential","archive-verify","archive-backup","archive-restore","implementations","implementation-export"]}),
    )
}
