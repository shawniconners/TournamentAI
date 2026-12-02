//! Bounded per-launch, SID-only diagnostic channel. Never writes an owned archive.
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{LocalFree, INVALID_HANDLE_VALUE},
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::PIPE_ACCESS_INBOUND,
    System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PeekNamedPipe, PIPE_NOWAIT, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE,
    },
};
pub const ENV: &str = "TOURNAMENTAI_STARTUP_RECEIPT_V1";
fn name(token: &str) -> io::Result<String> {
    if !crate::package::valid_digest(token) {
        return Err(io::Error::other("startup_token"));
    }
    Ok(format!(
        r"\\.\pipe\TournamentAI.Startup.v1.{}.{}",
        crate::windows::current_sid()?,
        token
    ))
}
pub struct Receipt {
    file: File,
    pub token: String,
    buffer: Vec<u8>,
}
impl Receipt {
    pub fn create() -> io::Result<Self> {
        let token = crate::nonce()?;
        let path: Vec<u16> = name(&token)?.encode_utf16().chain(Some(0)).collect();
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{})", crate::windows::current_sid()?)
            .encode_utf16()
            .chain(Some(0))
            .collect();
        // SAFETY: descriptor is alive through creation; handle is owned exactly once.
        unsafe {
            let mut descriptor = ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                ptr::null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let attrs = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let handle = CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_INBOUND | 0x00080000,
                PIPE_TYPE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                2048,
                2048,
                0,
                &attrs,
            );
            LocalFree(descriptor);
            if handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            Ok(Self {
                file: File::from_raw_handle(handle),
                token,
                buffer: Vec::new(),
            })
        }
    }
    pub fn poll(&mut self, pid: u32) -> io::Result<Option<Value>> {
        // Nonblocking server; absence of a receipt also supports older runtimes.
        let mut available = 0;
        unsafe {
            ConnectNamedPipe(self.file.as_raw_handle(), ptr::null_mut());
            if PeekNamedPipe(
                self.file.as_raw_handle(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut available,
                ptr::null_mut(),
            ) == 0
            {
                return Ok(None);
            }
        }
        if available == 0 {
            return Ok(None);
        }
        if available > 2048 || self.buffer.len() + available as usize > 2048 {
            return Err(io::Error::other("startup_receipt_limit"));
        }
        let mut bytes = vec![0; available as usize];
        let n = self.file.read(&mut bytes)?;
        self.buffer.extend_from_slice(&bytes[..n]);
        let Some(end) = self.buffer.iter().position(|b| *b == b'\n') else {
            return Ok(None);
        };
        let value: Value = serde_json::from_slice(&self.buffer[..end])
            .map_err(|_| io::Error::other("startup_receipt_schema"))?;
        if value["protocol"] != 1 || value["token"] != self.token || value["pid"] != pid {
            return Err(io::Error::other("startup_receipt_identity"));
        }
        if value["code"].as_str().is_none_or(|s| {
            s.len() > 100 || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        }) {
            return Err(io::Error::other("startup_receipt_schema"));
        }
        Ok(Some(value))
    }
}
pub fn send(code: &str, ready: bool) {
    let Ok(token) = std::env::var(ENV) else {
        return;
    };
    let Ok(path) = name(&token) else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().write(true).open(path) {
        let value = json!({"protocol":1,"token":token,"pid":std::process::id(),"ready":ready,"code":code,"profile":crate::build_info()["profile"]});
        if let Ok(mut bytes) = serde_json::to_vec(&value) {
            bytes.push(b'\n');
            let _ = file.write_all(&bytes);
        }
    }
}
pub fn failure(error: &io::Error) {
    let text = error.to_string();
    let code = if text.len() <= 100 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        text
    } else if let Some(n) = error.raw_os_error() {
        format!("startup_os_error_{n}")
    } else {
        "startup_initialization_failed".into()
    };
    send(&code, false);
}
