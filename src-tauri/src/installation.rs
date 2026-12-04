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
        "Software\\TournamentAI\\Desktop\\preview-10\\{}",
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
fn adapter() -> Result<PathBuf, String> {
    let exe = directory()?.join("tournamentai-mcp.exe");
    if !exe.is_file() {
        return Err("The AI connection component is missing. Repair TournamentAI.".into());
    }
    Ok(exe)
}
fn codex_executable() -> PathBuf {
    // Desktop Codex carries its CLI even when Explorer's PATH has no Codex entry.
    // Restrict discovery to that installation's version directories, then retain
    // PATH lookup for separately installed CLIs and custom installations.
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        if let Some(exe) = installed_codex(&PathBuf::from(local).join("OpenAI/Codex/bin")) {
            return exe;
        }
    }
    PathBuf::from("codex.exe")
}
fn installed_codex(root: &std::path::Path) -> Option<PathBuf> {
    std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if name.len() != 16 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let exe = entry.path().join("codex.exe");
            let metadata = std::fs::metadata(&exe).ok()?;
            if !metadata.is_file() {
                return None;
            }
            Some((metadata.modified().ok()?, exe))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, exe)| exe)
}
#[cfg(test)]
mod connection_tests {
    #[test]
    #[ignore = "requires installed Desktop Codex; read-only version probe"]
    fn desktop_codex_is_found_without_a_path_entry() {
        let executable = super::codex_executable();
        assert!(executable.is_absolute() && executable.is_file());
        let output = std::process::Command::new(executable)
            .arg("--version")
            .env(
                "PATH",
                std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32"),
            )
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).starts_with("codex-cli "));
    }
}
fn codex(arguments: &[String]) -> Result<std::process::Output, String> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let output = std::env::temp_dir().join(format!(
        "connection-{}.tmp",
        tournamentai_science_host::nonce().map_err(|_| "Connection unavailable")?
    ));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&output)
        .map_err(|_| "Connection setup is unavailable")?;
    let mut command = Command::new(codex_executable());
    command
        .args(arguments)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(Stdio::null());
    let result = (|| {
        let mut child = command
            .spawn()
            .map_err(|_| "Install Codex before connecting it to TournamentAI.")?;
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if let Some(status) = child.try_wait().map_err(|_| "Connection setup failed")? {
                if std::fs::metadata(&output)
                    .map_err(|_| "Connection setup failed")?
                    .len()
                    > 65536
                {
                    return Err("Connection response is too large".into());
                }
                let stdout = std::fs::read(&output).map_err(|_| "Connection setup failed")?;
                return Ok(std::process::Output {
                    status,
                    stdout,
                    stderr: Vec::new(),
                });
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Codex did not respond. Try connecting again.".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })();
    let _ = std::fs::remove_file(output);
    result
}
pub fn connection(workspace: PathBuf, connect: bool) -> Result<Value, String> {
    let exe = adapter()?;
    let args = vec![
        "--workspace".to_string(),
        workspace.to_string_lossy().into_owned(),
        "--instance".into(),
        namespace()?,
        "--connection-v2".into(),
    ];
    if connect {
        let mut command = vec![
            "mcp".into(),
            "add".into(),
            "tournamentai".into(),
            "--".into(),
            exe.to_string_lossy().into_owned(),
        ];
        command.extend(args.clone());
        if !codex(&command)?.status.success() {
            return Err("Codex could not save the connection. Your other settings were not changed by TournamentAI.".into());
        }
    }
    let ready = codex(&[
        "mcp".into(),
        "get".into(),
        "tournamentai".into(),
        "--json".into(),
    ])
    .ok()
    .filter(|v| v.status.success())
    .and_then(|v| serde_json::from_slice::<Value>(&v.stdout).ok())
    .is_some_and(|v| {
        v["transport"]["command"] == exe.to_string_lossy().as_ref()
            && v["transport"]["args"] == json!(args)
            && v["enabled"] != false
    });
    Ok(json!({"autostart":startup_read()?,"connectionReady":ready}))
}
pub fn preferences() -> Result<Value, String> {
    Ok(json!({"autostart":startup_read()?,"version":env!("CARGO_PKG_VERSION")}))
}
pub fn documentation() -> Result<(), String> {
    // Installed instructions match this preview; no renderer-supplied path.
    let instructions = directory()?.join("GETTING-STARTED.txt");
    if !instructions.is_file() {
        return Err("Documentation is missing. Repair TournamentAI.".into());
    }
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            ptr::null_mut(),
            wide("open").as_ptr(),
            wide(&instructions).as_ptr(),
            ptr::null(),
            ptr::null(),
            1,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err("Documentation could not be opened".into())
    }
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Read,
    ConnectionStatus,
    Documentation,
    Startup { enabled: bool },
    Connect,
}
