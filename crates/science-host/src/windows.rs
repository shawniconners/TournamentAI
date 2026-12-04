use std::{
    ffi::{c_void, OsString},
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        },
        GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    },
    System::Threading::{
        CreateProcessW, GetCurrentProcess, OpenProcessToken, TerminateProcess, WaitForSingleObject,
        CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, PROCESS_INFORMATION, STARTUPINFOW,
    },
};

#[derive(Clone)]
pub struct Endpoint {
    pub name: String,
    sid: String,
}

pub struct DetachedChild {
    handle: OwnedHandle,
    pid: u32,
    receipt: std::sync::Mutex<crate::startup::Receipt>,
}

impl DetachedChild {
    /// Whole-process observations for isolated lifecycle tests, not progress data.
    pub fn memory(&self) -> io::Result<(usize, usize, usize)> {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        };
        let mut c: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        // Safety: owned live process handle and initialized correctly sized buffer.
        if unsafe {
            K32GetProcessMemoryInfo(
                self.handle.as_raw_handle(),
                (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
                c.cb,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok((c.WorkingSetSize, c.PeakWorkingSetSize, c.PrivateUsage))
    }
    pub fn exited(&self) -> io::Result<bool> {
        match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn terminate(&self) -> io::Result<()> {
        unsafe {
            if TerminateProcess(self.handle.as_raw_handle(), 1) == 0 {
                return Err(io::Error::last_os_error());
            }
            if WaitForSingleObject(self.handle.as_raw_handle(), 5000) != WAIT_OBJECT_0 {
                return Err(io::Error::other(
                    "Failed to reap unresponsive startup process",
                ));
            }
        }
        Ok(())
    }
    pub fn startup_diagnostic(&self) -> io::Result<Option<serde_json::Value>> {
        self.receipt.lock().unwrap().poll(self.pid)
    }
    pub fn exit_code(&self) -> io::Result<u32> {
        let mut code = 0;
        if unsafe {
            windows_sys::Win32::System::Threading::GetExitCodeProcess(
                self.handle.as_raw_handle(),
                &mut code,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(code)
    }
}

/// A synchronized handle pins the observed process, so PID reuse cannot change
/// the process awaited during an authorized handoff. No terminate right is held.
pub struct ObservedProcess(OwnedHandle);
impl ObservedProcess {
    pub fn pin(pid: u32) -> io::Result<Self> {
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }
    pub async fn wait(&self) -> io::Result<()> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            match unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) } {
                WAIT_OBJECT_0 => return Ok(()),
                WAIT_TIMEOUT if std::time::Instant::now() < deadline => {
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await
                }
                _ => return Err(io::Error::other("original_process_termination_unconfirmed")),
            }
        }
    }
}

/// A handle pins both lifetime and creation identity. Only the verified pipe server
/// can supply a target; callers cannot turn an arbitrary PID into an emergency stop.
pub struct ControlledProcess {
    handle: OwnedHandle,
    identity: serde_json::Value,
}
fn process_identity(
    handle: windows_sys::Win32::Foundation::HANDLE,
) -> io::Result<serde_json::Value> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetProcessTimes, QueryFullProcessImageNameW},
    };
    let mut c: FILETIME = unsafe { std::mem::zeroed() };
    let mut e = c;
    let mut k = c;
    let mut u = c;
    let mut path = vec![0u16; 32768];
    let mut size = path.len() as u32;
    if unsafe { GetProcessTimes(handle, &mut c, &mut e, &mut k, &mut u) } == 0
        || unsafe { QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut size) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(
        serde_json::json!({"created":((c.dwHighDateTime as u64)<<32)|c.dwLowDateTime as u64,"executable":String::from_utf16_lossy(&path[..size as usize])}),
    )
}
pub fn current_process_identity() -> io::Result<serde_json::Value> {
    process_identity(unsafe { GetCurrentProcess() })
}
pub fn pipe_server_pid(pipe: &impl AsRawHandle) -> io::Result<u32> {
    let mut pid = 0;
    if unsafe {
        windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
            pipe.as_raw_handle(),
            &mut pid,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(pid)
}
impl ControlledProcess {
    pub fn pin(pid: u32, expected: &serde_json::Value) -> io::Result<Self> {
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        };
        let h = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
                0,
                pid,
            )
        };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(h) };
        let actual = process_identity(handle.as_raw_handle())?;
        let path = std::path::Path::new(
            actual["executable"]
                .as_str()
                .ok_or_else(|| io::Error::other("runtime_identity"))?,
        );
        if actual != *expected
            || !path
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case("tournamentai-science-host.exe"))
        {
            return Err(io::Error::other("runtime_identity_changed"));
        }
        Ok(Self {
            handle,
            identity: actual,
        })
    }
    pub fn exited(&self) -> io::Result<bool> {
        match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
    pub fn verify_image(&self, sha256: &str) -> io::Result<()> {
        let actual = process_identity(self.handle.as_raw_handle())?;
        if actual != self.identity
            || crate::digest(&std::fs::read(actual["executable"].as_str().unwrap())?) != sha256
        {
            return Err(io::Error::other("runtime_installation_changed"));
        }
        Ok(())
    }
    pub fn terminate(&self, sha256: &str) -> io::Result<()> {
        if self.exited()? {
            return Ok(());
        }
        self.verify_image(sha256)?;
        if unsafe { TerminateProcess(self.handle.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

pub fn spawn_engine(executable: &Path, test_id: Option<&str>) -> io::Result<DetachedChild> {
    spawn_engine_in_workspace(executable, test_id, None)
}
pub fn spawn_engine_in_workspace(
    executable: &Path,
    test_id: Option<&str>,
    workspace: Option<&Path>,
) -> io::Result<DetachedChild> {
    spawn_engine_with_residency(executable, test_id, workspace, false)
}
pub fn spawn_engine_with_residency(
    executable: &Path,
    test_id: Option<&str>,
    workspace: Option<&Path>,
    resident: bool,
) -> io::Result<DetachedChild> {
    let receipt = crate::startup::Receipt::create()?;
    // Per-process environment, not a process-global mutation. Old hosts ignore it.
    let mut variables: Vec<_> = std::env::vars_os()
        .filter(|(k, _)| {
            !k.to_string_lossy()
                .eq_ignore_ascii_case(crate::startup::ENV)
        })
        .collect();
    variables.push((crate::startup::ENV.into(), receipt.token.clone().into()));
    variables.sort_by_key(|(k, _)| k.to_string_lossy().to_uppercase());
    let mut environment: Vec<u16> = Vec::new();
    for (k, v) in variables {
        environment.extend(k.encode_wide());
        environment.push(b'=' as u16);
        environment.extend(v.encode_wide());
        environment.push(0);
    }
    environment.push(0);
    let application: Vec<u16> = executable
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut command = OsString::from("\"");
    command.push(executable);
    command.push("\" --serve");
    if let Some(id) = test_id {
        // Validate before constructing a Windows command line.
        Endpoint::test_instance(id)?;
        command.push(format!(" --test-instance {id}"));
    }
    if let Some(workspace) = workspace {
        let workspace: std::path::PathBuf = workspace.components().collect();
        if !workspace.is_absolute()
            || workspace.file_name().is_none()
            || workspace
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            || workspace
                .as_os_str()
                .encode_wide()
                .any(|c| c == 0 || c == 34)
        {
            return Err(io::Error::other("workspace_path"));
        }
        command.push(" --workspace \"");
        command.push(workspace);
        command.push("\"");
    }
    if resident {
        command.push(" --resident true");
    }
    let mut command: Vec<u16> = command.encode_wide().chain(Some(0)).collect();
    // Unlike std::Command on stable Rust, explicitly disable ALL handle inheritance.
    // This prevents detached engines holding launcher/terminal output pipes open.
    unsafe {
        let mut startup: STARTUPINFOW = std::mem::zeroed();
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        let mut process: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(
            application.as_ptr(),
            command.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            DETACHED_PROCESS
                | CREATE_NEW_PROCESS_GROUP
                | windows_sys::Win32::System::Threading::CREATE_UNICODE_ENVIRONMENT,
            environment.as_ptr().cast(),
            ptr::null(),
            &startup,
            &mut process,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        CloseHandle(process.hThread);
        Ok(DetachedChild {
            handle: OwnedHandle::from_raw_handle(process.hProcess),
            pid: process.dwProcessId,
            receipt: std::sync::Mutex::new(receipt),
        })
    }
}

impl Endpoint {
    pub fn bulk(&self, token: &str) -> Self {
        Self {
            name: format!("{}.Bulk.{token}", self.name),
            sid: self.sid.clone(),
        }
    }
    pub fn current_user() -> io::Result<Self> {
        let sid = current_sid()?;
        Ok(Self {
            name: format!(r"\\.\pipe\TournamentAI.ScienceHost.Prototype.v1.{sid}"),
            sid,
        })
    }

    // Isolated namespaces let subprocess tests avoid touching a user's real experiment.
    pub fn test_instance(id: &str) -> io::Result<Self> {
        if id.is_empty()
            || id.len() > 80
            || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid test instance ID",
            ));
        }
        let mut endpoint = Self::current_user()?;
        endpoint.name.push_str(&format!(".Test.{id}"));
        Ok(endpoint)
    }

    pub fn pipe_name(&self) -> &str {
        &self.name
    }

    pub fn listen(&self, first: bool) -> io::Result<NamedPipeServer> {
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{})", self.sid)
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut descriptor = ptr::null_mut();
        // Windows allocates the descriptor; it remains alive through pipe creation below.
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                ptr::null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut attrs = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let result = ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(
                    &self.name,
                    (&mut attrs as *mut SECURITY_ATTRIBUTES).cast::<c_void>(),
                );
            LocalFree(descriptor);
            result
        }
    }
}

pub(crate) fn current_sid() -> io::Result<String> {
    // All raw pointers refer to Windows-owned objects or appropriately aligned buffers.
    unsafe {
        let mut token = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            let mut size = 0;
            GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut size);
            if size == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
            if GetTokenInformation(
                token,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
            let mut text = ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut len = 0;
            while *text.add(len) != 0 {
                len += 1;
            }
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
            LocalFree(text.cast());
            Ok(sid)
        })();
        CloseHandle(token);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::{
        Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
        },
        DACL_SECURITY_INFORMATION,
    };
    #[test]
    fn control_and_bulk_dacl_are_protected_and_current_sid_only() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _enter = rt.enter();
        let ep = Endpoint::test_instance(&crate::nonce().unwrap()).unwrap();
        for ep in [ep.clone(), ep.bulk(&crate::nonce().unwrap())] {
            let pipe = ep.listen(true).unwrap();
            unsafe {
                let mut sd = ptr::null_mut();
                assert_eq!(
                    GetSecurityInfo(
                        pipe.as_raw_handle(),
                        SE_KERNEL_OBJECT,
                        DACL_SECURITY_INFORMATION,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                        &mut sd
                    ),
                    0
                );
                let mut text = ptr::null_mut();
                assert_ne!(
                    ConvertSecurityDescriptorToStringSecurityDescriptorW(
                        sd,
                        1,
                        DACL_SECURITY_INFORMATION,
                        &mut text,
                        ptr::null_mut()
                    ),
                    0
                );
                let mut n = 0;
                while *text.add(n) != 0 {
                    n += 1;
                }
                let sddl = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
                LocalFree(text.cast());
                LocalFree(sd);
                // The kernel maps GENERIC_ALL to FILE_ALL_ACCESS on a pipe.
                assert_eq!(sddl, format!("D:P(A;;FA;;;{})", ep.sid));
            }
        }
    }
}
