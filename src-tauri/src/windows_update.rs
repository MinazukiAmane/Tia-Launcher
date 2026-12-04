use crate::{installation::{self, Scope}, package_update, paths};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::{INFINITE, WaitForSingleObject},
    UI::{
        Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};

pub const PRODUCTION_GUID: &str = "9740b805-18aa-59a9-80e6-10324b8f739e";
const MAX_INSTALLER: u64 = 512 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    launcher: PathBuf,
    signature: String,
    version: String,
}

pub fn hand_off(bytes: &[u8], signature: &str, version: &str) -> Result<()> {
    let launcher = std::env::current_exe()?;
    installation::windows_context(&launcher, PRODUCTION_GUID)?;
    ensure!(
        (bytes.len() as u64) <= MAX_INSTALLER,
        "The installer is too large"
    );
    let helper = launcher.with_file_name("Tia Updater.exe");
    let directory = tempfile::Builder::new().prefix("tia-update-").tempdir()?;
    let staged = directory.path().join("Tia Updater.exe");
    fs::copy(helper, &staged).context("The launcher updater could not be prepared")?;
    fs::write(directory.path().join("Tia Setup.exe"), bytes)?;
    let mut child = Command::new(&staged)
        .arg("--apply-signed-update")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()?;
    let result = (|| -> Result<()> {
        let mut input = child.stdin.take().context("Updater input is unavailable")?;
        let request = Request {
            launcher,
            signature: signature.into(),
            version: version.into(),
        };
        serde_json::to_writer(&mut input, &request)?;
        input.write_all(b"\n")?;
        let mut response = String::new();
        BufReader::new(
            child
                .stdout
                .take()
                .context("Updater output is unavailable")?,
        )
        .take(4096)
        .read_line(&mut response)?;
        ensure!(
            !response.trim().is_empty(),
            "The launcher updater exited before it could start the installer"
        );
        ensure!(
            response.trim() == "ready",
            "{}",
            response.trim().trim_start_matches("error: ")
        );
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    } else {
        let _ = directory.keep();
    }
    result
}

fn installer_file(path: &Path) -> Result<File> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && !paths::linked(&metadata) && metadata.len() <= MAX_INSTALLER,
        "Invalid launcher installer"
    );
    // Keep the verified file open without write or delete sharing through ShellExecute.
    let file = OpenOptions::new().read(true).share_mode(1).open(path)?;
    Ok(file)
}

fn verified_install(
    request: &Request,
    path: &Path,
) -> Result<(File, installation::InstallContext)> {
    let context = installation::windows_context(&request.launcher, PRODUCTION_GUID)?;
    let mut file = installer_file(path)?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_INSTALLER + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        (bytes.len() as u64) <= MAX_INSTALLER,
        "The installer is too large"
    );
    let config: serde_json::Value = serde_json::from_str(include_str!("../native-updates.json"))?;
    let key = config["publicKey"]
        .as_str()
        .context("Missing updater key")?;
    package_update::verify(
        &bytes,
        &request.signature,
        key,
        &request.version,
        env!("CARGO_PKG_VERSION"),
    )?;
    Ok((file, context))
}

pub fn run() -> Result<()> {
    ensure!(
        std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == "--apply-signed-update"),
        "Start the updater from Tia Launcher."
    );
    let executable = std::env::current_exe()?;
    let directory = executable.parent().context("Missing update folder")?;
    let path = directory.join("Tia Setup.exe");
    let result = (|| -> Result<()> {
        let mut input = std::io::stdin().lock();
        let mut line = String::new();
        (&mut input).take(32768).read_line(&mut line)?;
        let request: Request = serde_json::from_str(&line)?;
        let (file, context) = verified_install(&request, &path)?;
        let args = installation::preserve_arguments(
            vec!["/S".into(), "/UPDATE".into(), "/R".into()],
            &context,
        )?
        .join(" ");
        let file_name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let args: Vec<u16> = args.encode_utf16().chain(Some(0)).collect();
        let verb = match context.scope {
            Scope::AllUsers => "runas",
            Scope::CurrentUser => "open",
        };
        let verb: Vec<u16> = verb.encode_utf16().chain(Some(0)).collect();
        let mut startup = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: verb.as_ptr(),
            lpFile: file_name.as_ptr(),
            lpParameters: args.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        if unsafe { ShellExecuteExW(&mut startup) } == 0 {
            return Err(std::io::Error::last_os_error())
                .context("Windows could not start the installer");
        }
        println!("ready");
        drop(file);
        if !startup.hProcess.is_null() {
            unsafe {
                WaitForSingleObject(startup.hProcess, INFINITE);
                CloseHandle(startup.hProcess);
            }
            let _ = fs::remove_file(&path);
        }
        Ok(())
    })();
    if let Err(error) = &result {
        println!("error: {error}");
    }
    result
}
