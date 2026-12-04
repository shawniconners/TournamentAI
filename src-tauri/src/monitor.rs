use serde_json::Value;
use std::path::PathBuf;
use tournamentai_application_api::Application;
pub struct Monitor {
    pub client: Result<Application, String>,
    pub emergency: std::sync::atomic::AtomicBool,
}
impl Default for Monitor {
    fn default() -> Self {
        Self {
            client: (|| {
                Application::with_workspace(
                    &crate::installation::namespace()?,
                    crate::installation::workspace()?,
                )
            })(),
            emergency: std::sync::atomic::AtomicBool::new(false),
        }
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
        .client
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
    if request.action == "stop_now" {
        state
            .emergency
            .store(true, std::sync::atomic::Ordering::Release);
    }
    let close = request.action == "shutdown";
    let result = state
        .client
        .as_ref()
        .map_err(Clone::clone)?
        .monitor_control(request)
        .await?;
    if close && !state.emergency.load(std::sync::atomic::Ordering::Acquire) {
        window
            .close()
            .map_err(|_| "TournamentAI stopped; close this window.")?;
    }
    Ok(result)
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
        .client
        .as_ref()
        .map_err(Clone::clone)?
        .launch_resident(&host()?, "release")
        .await?;
    state
        .emergency
        .store(false, std::sync::atomic::Ordering::Release);
    crate::background::ensure()?;
    Ok(())
}
#[tauri::command]
pub async fn monitor_installation(
    window: tauri::WebviewWindow,
    _state: tauri::State<'_, Monitor>,
    request: crate::installation::Action,
) -> Result<Value, String> {
    allowed(&window)?;
    let workspace = crate::installation::workspace()?;
    tokio::task::spawn_blocking(move || match request {
        crate::installation::Action::Startup { enabled } => {
            crate::installation::startup_set_for(enabled, workspace)?;
            Ok(serde_json::json!({"autostart":crate::installation::startup_read()?}))
        }
        crate::installation::Action::Read => {
            Ok(serde_json::json!({"autostart":crate::installation::startup_read()?}))
        }
        crate::installation::Action::ConnectionStatus => {
            crate::installation::connection(workspace, false)
        }
        crate::installation::Action::Connect => crate::installation::connection(workspace, true),
    })
    .await
    .map_err(|_| "Connection setup unavailable".to_string())?
}
#[tauri::command]
pub async fn monitor_detail(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Monitor>,
    instance: String,
    workspace_id: String,
    view: String,
    id: Option<String>,
) -> Result<Value, String> {
    allowed(&window)?;
    state
        .client
        .as_ref()
        .map_err(Clone::clone)?
        .monitor_detail(&instance, &workspace_id, &view, id.as_deref())
        .await
}
