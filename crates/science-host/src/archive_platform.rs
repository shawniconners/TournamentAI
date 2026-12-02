#[cfg(windows)]
mod imp {
    //! Windows ownership, publication and free-space boundary for local workspaces.
    use std::{
        fs::{File, OpenOptions},
        io,
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        path::Path,
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, HANDLE},
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SetFileSecurityW,
            DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        },
        Storage::FileSystem::{
            GetDiskFreeSpaceExW, MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_WRITE_THROUGH,
        },
        System::Threading::CreateMutexW,
    };
    fn wide(path: &Path) -> Vec<u16> {
        // Rust already uses extended paths for std::fs. Direct Win32 calls must
        // do the same, especially SetFileSecurityW (not covered by manifest opt-in).
        let path = std::path::absolute(path).expect("validated absolute path");
        let text = path
            .to_str()
            .expect("validated workspace path encoding")
            .replace('/', "\\");
        let text = if text.starts_with(r"\\?\") {
            text
        } else if let Some(tail) = text.strip_prefix(r"\\") {
            format!(r"\\?\UNC\{tail}")
        } else {
            format!(r"\\?\{text}")
        };
        text.encode_utf16().chain(Some(0)).collect()
    }
    pub fn checked(path: &Path) -> io::Result<()> {
        if !path.is_absolute()
            || path
                .components()
                .any(|p| matches!(p, std::path::Component::ParentDir))
        {
            return Err(io::Error::other("workspace_path"));
        }
        // Bound support to the tested local Windows/SQLite layout. Reject device
        // namespaces, streams, ambiguous names and overlong components early.
        let text = path
            .to_str()
            .ok_or_else(|| io::Error::other("workspace_path_encoding"))?
            .replace('/', "\\");
        let local = text.strip_prefix(r"\\?\").unwrap_or(&text);
        if local.as_bytes().get(1) != Some(&b':')
            || !local.as_bytes()[0].is_ascii_alphabetic()
            || local.get(2..3) != Some("\\")
            || text.encode_utf16().count() > 1000
        {
            return Err(io::Error::other("workspace_layout_unsupported: use a local drive absolute path of at most 1000 UTF-16 units"));
        }
        for part in local[3..].split('\\').filter(|s| !s.is_empty()) {
            let stem = part.split('.').next().unwrap().to_ascii_uppercase();
            if part.encode_utf16().count() > 200
                || matches!(
                    stem.as_str(),
                    "CON"
                        | "PRN"
                        | "AUX"
                        | "NUL"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
                || part.ends_with([' ', '.'])
                || part.chars().any(|c| c < ' ' || "<>:\"|?*".contains(c))
            {
                return Err(io::Error::other("workspace_layout_unsupported: components must be unambiguous local names of at most 200 UTF-16 units"));
            }
        }
        for ancestor in path.ancestors() {
            match std::fs::symlink_metadata(ancestor) {
                Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                    return Err(io::Error::other("workspace_reparse"))
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    pub fn protect(path: &Path) -> io::Result<()> {
        let sid = crate::windows::current_sid()?;
        let text: Vec<u16> = format!("D:P(A;OICI;FA;;;{sid})\0").encode_utf16().collect();
        let mut descriptor = ptr::null_mut();
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                1,
                &mut descriptor,
                ptr::null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let ok = SetFileSecurityW(
                wide(path).as_ptr(),
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                descriptor,
            );
            LocalFree(descriptor);
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
    pub fn owner_lock(root: &Path) -> io::Result<File> {
        checked(root)?;
        std::fs::create_dir_all(root)?;
        checked(root)?;
        protect(root)?;
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(root.join(".owner.lock"))
    }
    pub struct IdentityLock(HANDLE);
    // SAFETY: this unnamed-owner mutex handle is only held for lifetime exclusion.
    // It has no thread-affine acquisition/release; the final owner closes it once.
    unsafe impl Send for IdentityLock {}
    // SAFETY: shared access never mutates or closes the handle before Drop.
    unsafe impl Sync for IdentityLock {}
    impl Drop for IdentityLock {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    pub fn identity_lock(id: &str) -> io::Result<IdentityLock> {
        let sid = crate::windows::current_sid()?;
        let text: Vec<u16> = format!("Local\\TournamentAI.Research.{sid}.{id}\0")
            .encode_utf16()
            .collect();
        let handle = unsafe { CreateMutexW(ptr::null(), 0, text.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe {
                CloseHandle(handle);
            };
            return Err(io::Error::other("workspace_owned"));
        }
        Ok(IdentityLock(handle))
    }
    pub fn create(path: &Path) -> io::Result<File> {
        checked(path)?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    }
    pub fn publish(source: &Path, dest: &Path) -> io::Result<()> {
        checked(source)?;
        checked(dest)?;
        if unsafe {
            MoveFileExW(
                wide(source).as_ptr(),
                wide(dest).as_ptr(),
                MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub fn replace_metadata(source: &Path, dest: &Path) -> io::Result<()> {
        checked(source)?;
        checked(dest)?;
        if unsafe {
            MoveFileExW(
                wide(source).as_ptr(),
                wide(dest).as_ptr(),
                MOVEFILE_WRITE_THROUGH | 1,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub fn free(root: &Path) -> io::Result<u64> {
        let mut available = 0;
        if unsafe {
            GetDiskFreeSpaceExW(
                wide(root).as_ptr(),
                &mut available,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(available)
    }
}
#[cfg(windows)]
pub use imp::*;
#[cfg(not(windows))]
mod unsupported {
    use std::{fs::File, io, path::Path};
    pub struct IdentityLock;
    fn no<T>() -> io::Result<T> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows workspace storage only",
        ))
    }
    pub fn checked(_: &Path) -> io::Result<()> {
        no()
    }
    pub fn owner_lock(_: &Path) -> io::Result<File> {
        no()
    }
    pub fn identity_lock(_: &str) -> io::Result<IdentityLock> {
        no()
    }
    pub fn create(_: &Path) -> io::Result<File> {
        no()
    }
    pub fn publish(_: &Path, _: &Path) -> io::Result<()> {
        no()
    }
    pub fn free(_: &Path) -> io::Result<u64> {
        no()
    }
    pub fn replace_metadata(_: &Path, _: &Path) -> io::Result<()> {
        no()
    }
}
#[cfg(not(windows))]
pub use unsupported::*;
