//! Shared retained Windows path boundary. Never follows reparse-point ancestors.
use std::{os::windows::fs::MetadataExt, path::Path};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
type Result<T> = std::result::Result<T, &'static str>;
pub fn no_reparse(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("unsafe_path");
    }
    for p in path.ancestors() {
        match std::fs::symlink_metadata(p) {
            Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err("unsafe_path")
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("unsafe_path"),
        }
    }
    Ok(())
}
