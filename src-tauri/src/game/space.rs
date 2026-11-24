use anyhow::{Context, Result};
use std::path::Path;

pub fn available(path: &Path) -> Result<u64> {
    let path = path.ancestors().find(|p| p.exists()).context("The installation drive is unavailable")?;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
        let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        if unsafe { libc::statvfs(path.as_ptr(), info.as_mut_ptr()) } != 0 { return Err(std::io::Error::last_os_error().into()); }
        let info = unsafe { info.assume_init() };
        Ok((info.f_bavail as u64).saturating_mul(info.f_frsize as u64))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0;
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(path.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } == 0 { return Err(std::io::Error::last_os_error().into()); }
        Ok(free)
    }
}
pub fn ensure_available(path: &Path, required: u64) -> Result<()> {
    if required == 0 { return Ok(()); }
    let free = available(path)?;
    if required > free {
        return Err(std::io::Error::new(std::io::ErrorKind::StorageFull, format!("Not enough free space on the installation drive: need {required} bytes, available {free} bytes.")).into());
    }
    Ok(())
}

pub fn installation_budget(root: &Path, files: &[crate::manifest::ManifestFile], packages: &[super::model::Package]) -> Result<u64> {
    let mut growth = 0u64;
    let mut overlap = 0u64;
    for file in files {
        let path = crate::paths::within(root, &file.path)?;
        let existing = match std::fs::metadata(&path) {
            Ok(info) if info.is_file() => info.len(),
            Ok(_) => return Err(anyhow::anyhow!("A game file path is occupied by a directory.")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error.into()),
        };
        growth = growth.checked_add(file.size.saturating_sub(existing)).context("Installation size overflow")?;
        overlap = overlap.max(existing.min(file.size));
    }
    let mut remaining = 0u64;
    let mut seen = std::collections::HashSet::new();
    for package in packages {
        anyhow::ensure!(package.md5.len() == 32 && package.md5.bytes().all(|b| b.is_ascii_hexdigit()), "Invalid package hash");
        if !seen.insert(&package.md5) { continue; }
        let cached = crate::paths::within(root, &format!(".csore_download_tmp/parts/part-{}", package.md5))?;
        let current = std::fs::metadata(cached).map(|info| info.len()).unwrap_or(0);
        remaining = remaining.checked_add(package.size.saturating_sub(current)).context("Installation size overflow")?;
    }
    growth.checked_add(overlap).and_then(|n| n.checked_add(remaining)).context("Installation size overflow")
}
