//! Owner-only installation preferences; never part of the scientific runtime/MCP.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{os::windows::ffi::OsStrExt, path::PathBuf, ptr};
use windows_sys::Win32::System::Registry::*;

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}
pub fn directory() -> Result<PathBuf, String> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .ok_or("Installed executable location unavailable".into())
}
pub fn namespace() -> Result<String, String> {
    let s = std::env::var("TOURNAMENTAI_SCIENCE_TEST_INSTANCE")
        .unwrap_or_else(|_| "desktop-synthetic-v1".into());
    if s == "desktop-synthetic-v1"
        || (s.starts_with("desktop-test-")
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    {
        Ok(s)
    } else {
        Err("Invalid TournamentAI namespace".into())
    }
}
pub fn workspace() -> Result<PathBuf, String> {
    std::env::var_os("TOURNAMENTAI_RESEARCH_WORKSPACE")
        .map(PathBuf::from)
        .map_or_else(
            || {
                if let Some(saved) = saved_workspace()? {
                    return Ok(saved);
                }
                tournamentai_science_host::archive::default_path(&namespace()?)
                    .map_err(str::to_string)
            },
            Ok,
        )
}
// Only the isolated installation harness creates this marker. Persisting it makes
// test shortcuts/startup/uninstall safe even without the harness environment.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TestScope {
    namespace: String,
    workspace: PathBuf,
}
pub fn apply_test_scope() -> Result<(), String> {
    let p = directory()?.join("installation-test.json");
    match std::fs::read(p) {
        Ok(bytes) => {
            let s: TestScope = serde_json::from_slice(&bytes)
                .map_err(|_| "Invalid isolated installation scope")?;
            if !s.namespace.starts_with("desktop-test-")
                || !s
                    .namespace
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
                || !s.workspace.is_absolute()
            {
                return Err("Unsafe isolated installation scope".into());
            }
            if std::env::var("TOURNAMENTAI_SCIENCE_TEST_INSTANCE").is_ok_and(|n| n != s.namespace) {
                return Err("Installed test namespace mismatch".into());
            }
            std::env::set_var("TOURNAMENTAI_SCIENCE_TEST_INSTANCE", s.namespace);
            std::env::set_var("TOURNAMENTAI_RESEARCH_WORKSPACE", s.workspace);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Installation scope is unreadable".into()),
    }
}
pub fn write_test_scope(namespace: &str, workspace: PathBuf) -> Result<(), String> {
    if !namespace.starts_with("desktop-test-")
        || !namespace
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
        || !workspace.is_absolute()
    {
        return Err("Unsafe isolated installation scope".into());
    }
    std::fs::write(
        directory()?.join("installation-test.json"),
        serde_json::to_vec(&json!({"namespace":namespace,"workspace":workspace})).unwrap(),
    )
    .map_err(|_| "Cannot persist isolated installation scope".into())
}
pub fn remove_startup_if_owned() -> Result<(), String> {
    if startup_read()? {
        run_set(false)
    } else {
        Ok(())
    }
}
fn value_name() -> Result<String, String> {
    let n = namespace()?;
    Ok(if n == "desktop-synthetic-v1" {
        "TournamentAI".into()
    } else {
        format!("TournamentAI-{n}")
    })
}
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
fn startup_command() -> Result<String, String> {
    Ok(format!(
        "\"{}\" --background",
        std::env::current_exe()
            .map_err(|_| "Executable unavailable")?
            .display()
    ))
}
pub fn startup_read() -> Result<bool, String> {
    unsafe {
        let mut key = ptr::null_mut();
        let code = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        );
        if code == 2 {
            return Ok(false);
        }
        if code != 0 {
            return Err("Windows sign-in preference unavailable".into());
        }
        let mut kind = 0;
        let mut bytes = vec![0u16; 32768];
        let mut len = (bytes.len() * 2) as u32;
        let code = RegQueryValueExW(
            key,
            wide(value_name()?).as_ptr(),
            ptr::null(),
            &mut kind,
            bytes.as_mut_ptr().cast(),
            &mut len,
        );
        RegCloseKey(key);
        if code == 2 {
            return Ok(false);
        }
        if code != 0 || kind != REG_SZ {
            return Err("Windows sign-in preference unreadable".into());
        }
        let actual = String::from_utf16_lossy(&bytes[..(len as usize / 2).saturating_sub(1)]);
        Ok(actual == startup_command()?)
    }
}
fn run_set(enabled: bool) -> Result<(), String> {
    unsafe {
        let mut key = ptr::null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE | KEY_QUERY_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        ) != 0
        {
            return Err("Cannot save Windows sign-in preference".into());
        }
        let name = wide(value_name()?);
        let code = if enabled {
            let cmd = wide(startup_command()?);
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key, name.as_ptr())
        };
        RegCloseKey(key);
        if code == 0 || (!enabled && code == 2) {
            Ok(())
        } else {
            Err("Cannot save Windows sign-in preference".into())
        }
    }
}
fn preference_key() -> Result<Vec<u16>, String> {
    Ok(wide(format!(
        "Software\\TournamentAI\\Desktop\\{}",
        namespace()?
    )))
}
fn saved_workspace() -> Result<Option<PathBuf>, String> {
    unsafe {
        let mut key = ptr::null_mut();
        let code = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            preference_key()?.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        );
        if code == 2 {
            return Ok(None);
        }
        if code != 0 {
            return Err("Saved owner workspace unavailable".into());
        }
        let mut kind = 0;
        let mut data = vec![0u16; 32768];
        let mut len = (data.len() * 2) as u32;
        let code = RegQueryValueExW(
            key,
            wide("Workspace").as_ptr(),
            ptr::null(),
            &mut kind,
            data.as_mut_ptr().cast(),
            &mut len,
        );
        RegCloseKey(key);
        if code == 2 {
            return Ok(None);
        }
        if code != 0 || kind != REG_SZ || len < 2 || !len.is_multiple_of(2) {
            return Err("Saved owner workspace is invalid".into());
        }
        let root = PathBuf::from(String::from_utf16_lossy(&data[..len as usize / 2 - 1]));
        if !root.is_absolute() {
            return Err("Saved owner workspace must be absolute".into());
        }
        Ok(Some(root))
    }
}
pub fn startup_set(enabled: bool) -> Result<(), String> {
    startup_set_for(enabled, workspace()?)
}
pub fn startup_set_for(enabled: bool, workspace: PathBuf) -> Result<(), String> {
    unsafe {
        if !workspace.is_absolute() {
            return Err("Owner workspace must be absolute".into());
        }
        let mut key = ptr::null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            preference_key()?.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        ) != 0
        {
            return Err("Cannot preserve desktop preferences".into());
        }
        let desired = u32::from(enabled);
        let root = wide(workspace);
        let a = RegSetValueExW(
            key,
            wide("Workspace").as_ptr(),
            0,
            REG_SZ,
            root.as_ptr().cast(),
            (root.len() * 2) as u32,
        );
        let b = RegSetValueExW(
            key,
            wide("StartAtSignIn").as_ptr(),
            0,
            REG_DWORD,
            (&desired as *const u32).cast(),
            4,
        );
        RegCloseKey(key);
        if a != 0 || b != 0 {
            return Err("Cannot preserve desktop preferences".into());
        }
        run_set(enabled)
    }
}
pub fn connection(workspace: PathBuf) -> Result<Value, String> {
    let exe = directory()?.join("tournamentai-mcp.exe");
    if !exe.is_file() {
        return Err("Bundled MCP adapter is missing; repair TournamentAI".into());
    }
    let args = vec![
        "--workspace".to_string(),
        workspace.to_string_lossy().into_owned(),
        "--instance".into(),
        namespace()?,
        "--operate".into(),
        "--artifacts".into(),
        "--practice-data".into(),
        "--evaluation-results".into(),
        "--remote-acquisition".into(),
    ];
    let config = format!(
        "[mcp_servers.tournamentai]\ncommand = {}\nargs = {}\nenabled = true\n",
        serde_json::to_string(&exe.to_string_lossy()).unwrap(),
        serde_json::to_string(&args).unwrap()
    );
    Ok(
        json!({"config":config,"command":exe,"args":args,"autostart":startup_read()?,"configFile":"%USERPROFILE%\\.codex\\config.toml"}),
    )
}
pub fn copy(text: &str) -> Result<(), String> {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*},
    };
    unsafe {
        let bytes = wide(text);
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len() * 2);
        if h.is_null() {
            return Err("Clipboard allocation failed".into());
        }
        let p = GlobalLock(h);
        if p.is_null() {
            GlobalFree(h);
            return Err("Clipboard allocation failed".into());
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
        GlobalUnlock(h);
        if OpenClipboard(ptr::null_mut()) == 0 {
            GlobalFree(h);
            return Err("Clipboard is busy; try Copy again".into());
        }
        EmptyClipboard();
        let result = SetClipboardData(13, h);
        CloseClipboard();
        if result.is_null() {
            GlobalFree(h);
            return Err("Cannot copy configuration".into());
        }
        Ok(())
    }
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Read,
    Startup { enabled: bool },
    CopyConnection,
}
