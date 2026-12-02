//! Separate namespace; never reads TournamentAI service credentials.
use crate::Result;
pub struct Secret(zeroize::Zeroizing<String>);
impl Secret {
    pub fn new(s: String) -> Result<Self> {
        if s.is_empty() || s.len() > 2400 || !s.bytes().all(|b| (33..=126).contains(&b)) {
            return Err("acquisition_credential_invalid");
        }
        Ok(Self(zeroize::Zeroizing::new(s)))
    }
    pub(crate) fn value(&self) -> &str {
        &self.0
    }
    pub fn expose_to_worker(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted acquisition credential]")
    }
}
fn target(workspace: &str, binding: &str) -> Result<Vec<u16>> {
    if workspace.len() != 64
        || !workspace.bytes().all(|b| b.is_ascii_hexdigit())
        || binding.is_empty()
        || binding.len() > 200
        || !binding
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("acquisition_credential_binding");
    }
    Ok(
        format!("TournamentAI/acquisition/v1/{workspace}/{binding}\0")
            .encode_utf16()
            .collect(),
    )
}
#[cfg(windows)]
pub fn save(workspace: &str, binding: &str, secret: &Secret) -> Result<()> {
    use windows_sys::Win32::Security::Credentials::*;
    let target = target(workspace, binding)?;
    let record = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_ptr().cast_mut(),
        CredentialBlobSize: secret.value().len() as u32,
        CredentialBlob: secret.value().as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { CredWriteW(&record, 0) } == 0 {
        return Err("acquisition_credential_storage");
    }
    Ok(())
}
#[cfg(windows)]
pub fn load(workspace: &str, binding: &str) -> Result<Secret> {
    use windows_sys::Win32::Security::Credentials::*;
    let target = target(workspace, binding)?;
    let mut raw = std::ptr::null_mut();
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
        return Err("acquisition_credential_unavailable");
    }
    let result = unsafe {
        let r = &*raw;
        let bytes = std::slice::from_raw_parts(r.CredentialBlob, r.CredentialBlobSize as usize);
        let result = String::from_utf8(bytes.to_vec())
            .map_err(|_| "acquisition_credential_storage")
            .and_then(Secret::new);
        for n in 0..r.CredentialBlobSize as usize {
            std::ptr::write_volatile(r.CredentialBlob.add(n), 0);
        }
        CredFree(raw.cast());
        result
    };
    result
}
#[cfg(windows)]
pub fn remove(workspace: &str, binding: &str) -> Result<()> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::*;
    let target = target(workspace, binding)?;
    if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
        && unsafe { GetLastError() } != ERROR_NOT_FOUND
    {
        return Err("acquisition_credential_storage");
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn save(_: &str, _: &str, _: &Secret) -> Result<()> {
    Err("acquisition_platform")
}
#[cfg(not(windows))]
pub fn load(_: &str, _: &str) -> Result<Secret> {
    Err("acquisition_platform")
}
#[cfg(not(windows))]
pub fn remove(_: &str, _: &str) -> Result<()> {
    Err("acquisition_platform")
}
