//! Native Win32 tray/launcher. This path never initializes Tauri or WebView2.
use crate::installation::{self, wide};
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command},
    ptr,
};
use tournamentai_application_api::Application;
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};
const CALLBACK: u32 = WM_APP + 10;
const OPEN: u32 = WM_APP + 11;
const REFRESH: u32 = WM_APP + 12;
const CONTROL_COMPLETE: u32 = WM_APP + 13;
struct Background {
    runtime: tokio::runtime::Runtime,
    control: std::sync::Arc<Application>,
    identity: serde_json::Value,
    completion:
        std::sync::Arc<std::sync::Mutex<Vec<(&'static str, Result<serde_json::Value, String>)>>>,
    stopping: bool,
    emergency: bool,
    process: HANDLE,
    monitor: Option<Child>,
    icon: HICON,
    notify: NOTIFYICONDATAW,
    taskbar_created: u32,
}
fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
}
fn class() -> Result<Vec<u16>, String> {
    let endpoint =
        tournamentai_science_host::windows::Endpoint::test_instance(&installation::namespace()?)
            .map_err(|e| e.to_string())?;
    Ok(wide(format!(
        "TournamentAI.Background.{}",
        tournamentai_science_host::digest(endpoint.name.as_bytes())
    )))
}
fn existing() -> Result<HWND, String> {
    let c = class()?;
    Ok(unsafe { FindWindowW(c.as_ptr(), ptr::null()) })
}
pub fn ensure() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Command::new(exe)
        .arg("--background")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| "Background launcher unavailable")?;
    Ok(())
}
pub fn show_error(error: &str) {
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(error).as_ptr(),
            wide("TournamentAI").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
fn host() -> Result<PathBuf, String> {
    tournamentai_application_api::runtime::resolve(
        tournamentai_application_api::runtime::Mode::Release,
    )
}
fn ensure_runtime(rt: &tokio::runtime::Runtime, start: bool) -> Result<HANDLE, String> {
    let app = Application::desktop()?;
    let mut observed = rt
        .block_on(app.monitor_observe())
        .map_err(|e| e.to_string())?;
    if observed.is_none() {
        if !start {
            return Err("Runtime is offline".into());
        }
        let owner =
            Application::with_workspace(&installation::namespace()?, installation::workspace()?)?;
        rt.block_on(owner.launch_resident(&host()?, "release"))
            .map_err(|e| e.to_string())?;
        observed = rt
            .block_on(app.monitor_observe())
            .map_err(|e| e.to_string())?;
    }
    let v = observed.ok_or("Runtime did not become available")?;
    if v["resident"] != true {
        return Err("An existing nonresident runtime owns this endpoint. Preserve accepted work and explicitly shut it down when idle before relaunching.".into());
    }
    let pid = v["pid"]
        .as_u64()
        .ok_or("Runtime process identity unavailable")? as u32;
    let handle = unsafe {
        OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        )
    };
    if handle.is_null() {
        Err("Cannot observe the runtime process lifetime".into())
    } else {
        Ok(handle)
    }
}
unsafe extern "system" fn find_monitor(hwnd: HWND, param: LPARAM) -> i32 {
    let found = &mut *(param as *mut (u32, HWND));
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let mut caption = [0u16; 128];
    let n = GetWindowTextW(hwnd, caption.as_mut_ptr(), 128);
    if pid == found.0
        && GetWindow(hwnd, GW_OWNER).is_null()
        && String::from_utf16_lossy(&caption[..n as usize]) == "TournamentAI Control Panel"
    {
        found.1 = hwnd;
        0
    } else {
        1
    }
}
fn monitor_window(child: &Child) -> HWND {
    unsafe {
        let mut found = (child.id(), ptr::null_mut());
        EnumWindows(
            Some(find_monitor),
            (&mut found as *mut (u32, HWND)) as isize,
        );
        found.1
    }
}
impl Background {
    fn open(&mut self) -> Result<(), String> {
        if let Some(child) = self.monitor.as_mut() {
            if child.try_wait().map_err(|e| e.to_string())?.is_none() {
                let w = monitor_window(child);
                if !w.is_null() {
                    unsafe {
                        ShowWindow(w, SW_RESTORE);
                        SetForegroundWindow(w);
                    }
                }
                return Ok(());
            }
        }
        self.monitor = Some(
            Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
                .arg("--monitor")
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|_| "Monitor launch failed")?,
        );
        Ok(())
    }
    fn close_monitor(&mut self) {
        // Close gracefully and let the WebView process release installed files.
        // A stuck UI is not killed; installer file checks will refuse the update.
        if let Some(c) = self.monitor.as_mut() {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut sent = false;
            while matches!(c.try_wait(), Ok(None)) && std::time::Instant::now() < end {
                if !sent {
                    let w = monitor_window(c);
                    if !w.is_null() {
                        unsafe {
                            PostMessageW(w, WM_CLOSE, 0, 0);
                        }
                        sent = true;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
    }
    fn control(&mut self, hwnd: HWND, action: &'static str) -> Result<(), String> {
        let emergency = action == "stop_now";
        if self.stopping && !emergency {
            return Ok(());
        }
        self.stopping |= matches!(action, "shutdown" | "stop_now");
        self.emergency |= emergency;
        let app = self.control.clone();
        let identity = self.identity.clone();
        let completion = self.completion.clone();
        let hwnd = hwnd as usize;
        std::thread::Builder::new()
            .name("owner-intervention".into())
            .spawn(move || {
                let result = (|| {
                    let rt = runtime()?;
                    rt.block_on(
                        app.monitor_control(
                            tournamentai_science_desktop_client::monitor::Control {
                                instance: identity["instance"]
                                    .as_str()
                                    .ok_or("Runtime identity unavailable")?
                                    .into(),
                                workspace_id: identity["workspaceId"]
                                    .as_str()
                                    .ok_or("Workspace identity unavailable")?
                                    .into(),
                                action: action.into(),
                                arguments: serde_json::Value::Null,
                            },
                        ),
                    )
                    .map_err(|e| e.to_string())
                })();
                completion.lock().unwrap().push((action, result));
                unsafe {
                    PostMessageW(hwnd as HWND, CONTROL_COMPLETE, 0, 0);
                }
            })
            .map_err(|_| "Cannot start the stop request")?;
        Ok(())
    }
    fn refresh(&mut self, start: bool) -> Result<(), String> {
        let next = ensure_runtime(&self.runtime, start)?;
        unsafe {
            CloseHandle(self.process);
        }
        self.process = next;
        self.identity = self
            .runtime
            .block_on(self.control.monitor_observe())
            .map_err(|e| e.to_string())?
            .ok_or("TournamentAI is unavailable")?;
        Ok(())
    }
}
impl Drop for Background {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.notify);
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
            if !self.process.is_null() {
                CloseHandle(self.process);
            }
        }
    }
}
unsafe extern "system" fn handler(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(l as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 1;
    }
    let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Background;
    if p.is_null() {
        return DefWindowProcW(hwnd, msg, w, l);
    }
    // Popup menus and error dialogs dispatch nested window messages. Do not
    // retain a mutable state reference across those reentrant OS calls.
    if msg == (*p).taskbar_created {
        Shell_NotifyIconW(NIM_ADD, &(*p).notify);
        return 0;
    }
    match msg {
        OPEN => {
            if let Err(e) = (&mut *p).open() {
                show_error(&e);
            }
            0
        }
        REFRESH => {
            if let Err(e) = (&mut *p).refresh(l != 0) {
                if w != 0 {
                    show_error(&e);
                }
            }
            0
        }
        CALLBACK => {
            if l as u32 == WM_LBUTTONDBLCLK {
                if let Err(e) = (&mut *p).open() {
                    show_error(&e);
                }
            } else if l as u32 == WM_RBUTTONUP || l as u32 == WM_CONTEXTMENU {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, 1, wide("Open Control Panel").as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                AppendMenuW(menu, MF_STRING, 4, wide("Pause").as_ptr());
                AppendMenuW(menu, MF_STRING, 5, wide("Resume").as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                AppendMenuW(menu, MF_STRING, 2, wide("Shut down TournamentAI").as_ptr());
                AppendMenuW(menu, MF_STRING, 3, wide("Stop now").as_ptr());
                let mut point = std::mem::zeroed();
                GetCursorPos(&mut point);
                SetForegroundWindow(hwnd);
                TrackPopupMenu(
                    menu,
                    TPM_RIGHTBUTTON,
                    point.x,
                    point.y,
                    0,
                    hwnd,
                    ptr::null(),
                );
                if IsMenu(menu) != 0 {
                    DestroyMenu(menu);
                }
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
            0
        }
        WM_COMMAND => {
            match w & 0xffff {
                1 => {
                    if let Err(e) = (&mut *p).open() {
                        show_error(&e);
                    }
                }
                2..=5 => {
                    let action = match w & 0xffff {
                        2 => "shutdown",
                        3 => "stop_now",
                        4 => "pause",
                        _ => "resume",
                    };
                    if let Err(e) = (&mut *p).control(hwnd, action) {
                        show_error(&e);
                    }
                }
                _ => {}
            }
            0
        }
        CONTROL_COMPLETE => {
            let results = std::mem::take(&mut *(*p).completion.lock().unwrap());
            for (action, result) in results {
                match result {
                    Ok(_) if matches!(action, "shutdown" | "stop_now") => {
                        if !(*p).emergency {
                            (&mut *p).close_monitor();
                        }
                        DestroyWindow(hwnd);
                        return 0;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        if matches!(action, "shutdown" | "stop_now") {
                            (*p).stopping = false;
                        }
                        show_error(&format!("The stop could not be confirmed. Open the Control Panel to check, or use Stop now.\n\n{e}"));
                    }
                }
            }
            0
        }
        WM_TIMER => {
            if !(*p).stopping && WaitForSingleObject((*p).process, 0) == WAIT_OBJECT_0 {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_CLOSE => {
            (&mut *p).close_monitor();
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            Shell_NotifyIconW(NIM_DELETE, &(*p).notify);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
pub fn run(open: bool) -> Result<(), String> {
    run_internal(open, true)
}
pub fn attach() -> Result<(), String> {
    run_internal(false, false)
}
fn run_internal(open: bool, start: bool) -> Result<(), String> {
    unsafe {
        let c = class()?;
        let mutex = CreateMutexW(ptr::null(), 0, c.as_ptr());
        if mutex.is_null() {
            return Err("Background ownership unavailable".into());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(mutex);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(12);
            loop {
                let hwnd = existing()?;
                if !hwnd.is_null() {
                    PostMessageW(hwnd, REFRESH, usize::from(open), isize::from(start));
                    if open {
                        PostMessageW(hwnd, OPEN, 0, 0);
                    }
                    return Ok(());
                }
                if std::time::Instant::now() >= until {
                    return Err(
                        "Background launcher is starting; try opening TournamentAI again".into(),
                    );
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        let result = (|| {
            let rt = runtime()?;
            let process = ensure_runtime(&rt, start)?;
            let h = GetModuleHandleW(ptr::null());
            let icon = LoadImageW(
                ptr::null_mut(),
                wide(installation::directory()?.join("tray.ico")).as_ptr(),
                IMAGE_ICON,
                32,
                32,
                LR_LOADFROMFILE,
            ) as HICON;
            if icon.is_null() {
                CloseHandle(process);
                return Err("TournamentAI tray icon is missing; repair the installation".into());
            }
            let control = std::sync::Arc::new(Application::with_workspace(
                &installation::namespace()?,
                installation::workspace()?,
            )?);
            let identity = rt
                .block_on(control.monitor_observe())
                .map_err(|e| e.to_string())?
                .ok_or("TournamentAI is unavailable")?;
            let mut state = Box::new(Background {
                control,
                identity,
                completion: Default::default(),
                stopping: false,
                emergency: false,
                runtime: rt,
                process,
                monitor: None,
                icon,
                notify: std::mem::zeroed(),
                taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            });
            let wc = WNDCLASSW {
                lpfnWndProc: Some(handler),
                hInstance: h,
                lpszClassName: c.as_ptr(),
                ..std::mem::zeroed()
            };
            if RegisterClassW(&wc) == 0 {
                return Err("Background window registration failed".into());
            }
            let hwnd = CreateWindowExW(
                0,
                c.as_ptr(),
                c.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                h,
                (&mut *state as *mut Background).cast(),
            );
            if hwnd.is_null() {
                return Err("Background window creation failed".into());
            }
            state.notify.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            state.notify.hWnd = hwnd;
            state.notify.uID = 1;
            state.notify.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            state.notify.uCallbackMessage = CALLBACK;
            state.notify.hIcon = icon;
            let tip = wide("TournamentAI Control Panel");
            state.notify.szTip[..tip.len()].copy_from_slice(&tip);
            if Shell_NotifyIconW(NIM_ADD, &state.notify) == 0 {
                DestroyWindow(hwnd);
                return Err("Windows could not add the TournamentAI tray icon".into());
            }
            if SetTimer(hwnd, 1, 1000, None) == 0 {
                DestroyWindow(hwnd);
                return Err("Background lifetime timer failed".into());
            }
            if open {
                if let Err(e) = state.open() {
                    DestroyWindow(hwnd);
                    return Err(e);
                }
            }
            let mut message = std::mem::zeroed();
            loop {
                let code = GetMessageW(&mut message, ptr::null_mut(), 0, 0);
                if code == 0 {
                    break;
                }
                if code < 0 {
                    DestroyWindow(hwnd);
                    return Err("Background message loop failed".into());
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            Ok(())
        })();
        CloseHandle(mutex);
        result
    }
}
pub fn prepare_update() -> Result<(), String> {
    let rt = runtime()?;
    let app = Application::desktop()?;
    if let Some(v) = rt
        .block_on(app.monitor_observe())
        .map_err(|e| e.to_string())?
    {
        if v["busy"] != false || v["maintenance"] == true {
            return Err("runtime_busy: accepted work or maintenance is active".into());
        }
        rt.block_on(app.owner_shutdown_runtime())
            .map_err(|e| e.to_string())?;
    }
    let hwnd = existing()?;
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !existing()?.is_null() {
            if std::time::Instant::now() >= end {
                return Err("Close the TournamentAI Control Panel before updating".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    Ok(())
}
