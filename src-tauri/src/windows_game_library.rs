use crate::{installation, paths};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
    },
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        CreateDirectoryW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    },
    UI::Shell::{CSIDL_PROGRAM_FILES, SHGetFolderPathW},
};

pub const PREPARE_ARGUMENT: &str = "--prepare-game-library";

fn program_files() -> Result<PathBuf> {
    let mut buffer = [0u16; 260];
    let code = unsafe {
        SHGetFolderPathW(
            null_mut(),
            CSIDL_PROGRAM_FILES as i32,
            null_mut(),
            0,
            buffer.as_mut_ptr(),
        )
    };
    ensure!(code >= 0, "Windows Program Files could not be located.");
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .context("Invalid Program Files path")?;
    ensure!(end > 0, "Windows Program Files path is empty.");
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..end])))
}

#[cfg(feature = "desktop")]
fn user_sid() -> Result<String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER,
            TokenUser,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let mut token = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut size = 0;
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut size) };
    ensure!(
        (std::mem::size_of::<TOKEN_USER>() as u32..=65536).contains(&size),
        "Invalid Windows user token."
    );
    let mut buffer = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut sid = null_mut();
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let result = unsafe {
        let length = (0..184).find(|&index| *sid.add(index) == 0);
        let result =
            length.map(|length| String::from_utf16_lossy(std::slice::from_raw_parts(sid, length)));
        LocalFree(sid.cast());
        result
    };
    result.context("Invalid Windows account identifier.")
}

fn valid_account_sid(sid: &str) -> bool {
    sid.strip_prefix("S-1-5-21-")
        .or_else(|| sid.strip_prefix("S-1-12-1-"))
        .is_some_and(|rest| {
            let parts = rest.split('-');
            parts.clone().count() == 4
                && parts.into_iter().all(|part| {
                    !part.is_empty()
                        && part.bytes().all(|byte| byte.is_ascii_digit())
                        && part.parse::<u32>().is_ok()
                })
        })
}

#[cfg(test)]
mod tests {
    use super::{hold_directory, valid_account_sid};

    #[test]
    fn accepts_user_sids_and_rejects_groups_paths_and_sddl() {
        for sid in ["S-1-5-21-1-2-3-1001", "S-1-12-1-1-2-3-4"] {
            assert!(valid_account_sid(sid));
        }
        for sid in [
            "S-1-1-0",
            "S-1-5-32-545",
            "S-1-5-21-1-2-3-1001\\..",
            "S-1-5-21-1-2-3-1001)(A;;FA;;;WD)",
            "S-1-5-21-1-2-3-4294967296",
            "S-1-12-1-1-2-3",
        ] {
            assert!(!valid_account_sid(sid));
        }
    }

    #[test]
    fn pinned_directory_allows_creating_children() {
        let directory = tempfile::tempdir().unwrap();
        let _guard = hold_directory(directory.path()).unwrap();
        let library = directory.path().join("Games");
        std::fs::create_dir(&library).unwrap();
        tempfile::NamedTempFile::new_in(library).unwrap();
    }
}

// Pin the directories against renames and reparse-point changes during creation.
fn hold_directory(path: &Path) -> Result<File> {
    let directory = OpenOptions::new()
        .read(true)
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = directory.metadata()?;
    ensure!(
        metadata.is_dir() && !paths::linked(&metadata),
        "The game library cannot use linked folders."
    );
    Ok(directory)
}

pub fn prepare() -> Result<()> {
    let mut arguments = std::env::args();
    let _ = arguments.nth(1);
    let sid = arguments.next().context("Windows account is missing")?;
    ensure!(
        arguments.next().is_none() && valid_account_sid(&sid),
        "Invalid Windows account."
    );

    let executable = std::env::current_exe()?;
    let launcher = program_files()?.join("Tia Launcher");
    let _app = hold_directory(&launcher)?;
    let installed_directory = fs::canonicalize(&launcher)?;
    ensure!(
        executable
            .parent()
            .and_then(|path| fs::canonicalize(path).ok())
            .as_ref()
            == Some(&installed_directory)
            && installation::windows_context(&executable, crate::windows_update::PRODUCTION_GUID)?
                .scope
                == installation::Scope::AllUsers,
        "The game library helper must run from the all-users Tia Launcher installation."
    );

    let games = launcher.join("Games");
    match fs::create_dir(&games) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let _games = hold_directory(&games)?;

    // Give the requesting account Modify access to its own library and game files.
    let dacl = format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1301bf;;;{sid})");
    let dacl: Vec<u16> = dacl.encode_utf16().chain(Some(0)).collect();
    let mut descriptor = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            dacl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let directory = games.join(sid);
    let name: Vec<u16> = directory.as_os_str().encode_wide().chain(Some(0)).collect();
    let created = unsafe { CreateDirectoryW(name.as_ptr(), &attributes) };
    let error = (created == 0).then(io::Error::last_os_error);
    unsafe { LocalFree(descriptor) };
    if let Some(error) = error {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error.into());
        }
    }
    hold_directory(&directory)?;
    Ok(())
}

#[cfg(feature = "desktop")]
pub fn resolve_selection(chosen: PathBuf) -> Result<PathBuf> {
    use std::{
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr::null,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_CANCELLED, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };
    let launcher = program_files()?.join("Tia Launcher");
    let executable = std::env::current_exe()?;
    let Ok(installed_directory) = fs::canonicalize(&launcher) else {
        return Ok(chosen);
    };
    if executable
        .parent()
        .and_then(|path| fs::canonicalize(path).ok())
        .as_ref()
        != Some(&installed_directory)
    {
        return Ok(chosen);
    }
    let games = launcher.join("Games");
    let canonical_selection = fs::canonicalize(&chosen).ok();
    if canonical_selection.as_ref() != Some(&installed_directory)
        && canonical_selection.as_ref() != Some(&installed_directory.join("Games"))
    {
        return Ok(chosen);
    }
    let sid = user_sid()?;
    ensure!(
        valid_account_sid(&sid),
        "This Windows account cannot use the game library."
    );
    let directory = games.join(&sid);
    if !directory.try_exists()? {
        let worker = launcher.join("Tia Patcher.exe");
        let metadata = fs::symlink_metadata(&worker).context("Tia Patcher.exe is missing")?;
        ensure!(
            metadata.is_file() && !paths::linked(&metadata),
            "Invalid game library helper."
        );

        let file: Vec<u16> = worker.as_os_str().encode_wide().chain(Some(0)).collect();
        let parameters: Vec<u16> = format!("{PREPARE_ARGUMENT} {sid}")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let verb: Vec<u16> = "runas".encode_utf16().chain(Some(0)).collect();
        let mut operation = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: parameters.as_ptr(),
            lpDirectory: null(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        if unsafe { ShellExecuteExW(&mut operation) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_CANCELLED as i32) {
                anyhow::bail!(
                    "Game library setup was canceled. Choose another folder or try again."
                );
            }
            return Err(error).context("Could not start the game library helper.");
        }
        ensure!(
            !operation.hProcess.is_null(),
            "Could not wait for the game library helper."
        );
        let process = unsafe { OwnedHandle::from_raw_handle(operation.hProcess) };
        let mut status = 1;
        ensure!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0
                && unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut status) } != 0
                && status == 0,
            "Could not prepare the game library. Choose another folder or try again."
        );
    }
    let _games = hold_directory(&games)?;
    let _account = hold_directory(&directory)?;
    tempfile::NamedTempFile::new_in(&directory)
        .context("The game library is not writable. Choose another folder.")?;
    Ok(directory)
}
