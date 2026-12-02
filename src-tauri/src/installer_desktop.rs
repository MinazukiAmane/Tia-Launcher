use crate::installer::{InstallRequest, decode_ini, encode_ini};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

struct Setup {
    directory: PathBuf,
    preview: bool,
    config: std::collections::HashMap<String, String>,
    lock: Mutex<()>,
    phase: Mutex<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    version: String,
    operation: String,
    language: String,
    directory: String,
    scope: String,
    existing: bool,
    phase: String,
    required_bytes: u64,
    free_bytes: Option<u64>,
    preview: bool,
}
fn error(error: anyhow::Error) -> String {
    format!("{error:#}")
}
fn fields(setup: &Setup, name: &str) -> Result<std::collections::HashMap<String, String>> {
    decode_ini(&std::fs::read(setup.directory.join(name))?)
}
fn write(setup: &Setup, entries: &[(&str, &str)]) -> Result<()> {
    let bytes = encode_ini(entries)?;
    let temporary = setup.directory.join("request.pending");
    std::fs::write(&temporary, bytes)?;
    crate::paths::replace(&temporary, &setup.directory.join("request.ini"))?;
    Ok(())
}
fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, WaitForSingleObject},
        };
        let handle = OpenProcess(0x00100000, 0, pid);
        if handle.is_null() {
            return false;
        }
        let waiting = WaitForSingleObject(handle, 0) == 258;
        CloseHandle(handle);
        waiting
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        true
    }
}
fn free_space(path: &str) -> Option<u64> {
    #[cfg(windows)]
    unsafe {
        let root: Vec<u16> = format!("{}\\", path.get(..2)?)
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut free = 0;
        (windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            root.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) != 0)
            .then_some(free)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Some(20 * 1024 * 1024 * 1024)
    }
}
fn snapshot(setup: &Setup) -> Result<Info> {
    let config = &setup.config;
    let directory = config
        .get("Directory")
        .context("Missing installation folder")?
        .clone();
    let observed = fields(setup, "state.ini")
        .ok()
        .and_then(|s| s.get("Phase").cloned());
    let mut cached = setup.phase.lock().unwrap();
    let phase = crate::installer::advance_phase(&cached, observed.as_deref()).to_owned();
    let parent = config
        .get("Parent")
        .context("Missing installer process")?
        .parse()
        .context("Invalid installer process ID (Parent)")?;
    let phase = if !setup.preview && !alive(parent) && phase != "complete" {
        "failed".into()
    } else {
        phase
    };
    *cached = phase.clone();
    Ok(Info {
        version: config.get("Version").cloned().unwrap_or_default(),
        operation: config
            .get("Operation")
            .cloned()
            .unwrap_or_else(|| "install".into()),
        language: config
            .get("Language")
            .filter(|v| crate::installer::LANGUAGES.contains(&v.as_str()))
            .cloned()
            .unwrap_or_else(|| "en".into()),
        free_bytes: free_space(&directory),
        directory,
        scope: config.get("Scope").cloned().unwrap_or_else(|| "all".into()),
        existing: config.get("Existing").is_some_and(|v| v == "1"),
        phase,
        required_bytes: config
            .get("RequiredKB")
            .context("Missing package size")?
            .parse::<u64>()
            .context("Invalid package size (RequiredKB)")?
            .saturating_mul(1024),
        preview: setup.preview,
    })
}
fn local(window: &tauri::WebviewWindow) -> Result<()> {
    ensure!(
        window.label() == "installer",
        "Installer command unavailable"
    );
    Ok(())
}
#[tauri::command]
fn installer_info(window: tauri::WebviewWindow, setup: State<'_, Setup>) -> Result<Info, String> {
    local(&window).and_then(|_| snapshot(&setup)).map_err(error)
}
#[tauri::command]
async fn installer_folder(
    window: tauri::WebviewWindow,
    setup: State<'_, Setup>,
) -> Result<Option<String>, String> {
    local(&window).map_err(error)?;
    let info = snapshot(&setup).map_err(error)?;
    if info.operation == "uninstall" || info.existing || info.phase != "ready" {
        return Err("This installation folder is already selected.".into());
    }
    let chosen = window
        .app_handle()
        .dialog()
        .file()
        .set_title("Choose where to install Tia Launcher")
        .blocking_pick_folder();
    let Some(chosen) = chosen else {
        return Ok(None);
    };
    let mut path = chosen.into_path().map_err(|e| e.to_string())?;
    if path
        .file_name()
        .is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("Tia Launcher"))
    {
        path.push("Tia Launcher");
    }
    Ok(Some(path.to_string_lossy().into_owned()))
}
#[tauri::command]
fn installer_space(window: tauri::WebviewWindow, directory: String) -> Result<Option<u64>, String> {
    local(&window).map_err(error)?;
    crate::installer::validate_install_path(&directory).map_err(error)?;
    Ok(free_space(&directory))
}
#[tauri::command]
fn installer_open_policy(window: tauri::WebviewWindow, document: &str) -> Result<(), String> {
    local(&window).map_err(error)?;
    let url = match document {
        "terms" => crate::installer::TERMS_URL,
        "privacy" => crate::installer::PRIVACY_URL,
        _ => return Err("Unknown launcher policy.".into()),
    };
    window.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn installer_begin(
    window: tauri::WebviewWindow,
    setup: State<'_, Setup>,
    request: InstallRequest,
    remove_games: Option<bool>,
    accepted_terms: Option<bool>,
) -> Result<(), String> {
    local(&window).map_err(error)?;
    let _lock = setup.lock.lock().unwrap();
    let info = snapshot(&setup).map_err(error)?;
    if info.phase != "ready" {
        return Err("Installation has already started.".into());
    }
    if info.operation == "install" && !info.existing && accepted_terms != Some(true) {
        return Err("Accept the Terms of Service before installing.".into());
    }
    request.encode().map_err(error)?;
    if info.existing && request.directory != info.directory {
        return Err("Keep the existing launcher folder when updating.".into());
    }
    if info.operation == "install"
        && free_space(&request.directory).is_some_and(|free| free < info.required_bytes)
    {
        return Err("There is not enough free space. Choose another drive.".into());
    }
    if info.operation == "uninstall" && request.directory != info.directory {
        return Err("The uninstall folder cannot be changed.".into());
    }
    let remove_games = info.operation == "uninstall" && remove_games.unwrap_or(false);
    write(
        &setup,
        &[
            ("Action", &info.operation),
            ("Directory", &request.directory),
            ("Language", &request.language),
            ("RemoveGames", if remove_games { "1" } else { "0" }),
        ],
    )
    .map_err(error)?;
    *setup.phase.lock().unwrap() = "installing".into();
    if setup.preview {
        std::fs::write(
            setup.directory.join("state.ini"),
            encode_ini(&[("Phase", "installing")]).map_err(error)?,
        )
        .map_err(|e| e.to_string())?;
        let directory = setup.directory.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = std::fs::write(
                directory.join("state.ini"),
                encode_ini(&[("Phase", "complete")]).unwrap(),
            );
        });
    }
    Ok(())
}
#[tauri::command]
fn installer_close(
    window: tauri::WebviewWindow,
    setup: State<'_, Setup>,
    launch: bool,
) -> Result<(), String> {
    local(&window).map_err(error)?;
    let _lock = setup.lock.lock().unwrap();
    let info = snapshot(&setup).map_err(error)?;
    if info.phase == "installing" {
        return Err("Wait for installation to finish.".into());
    }
    if launch && (info.phase != "complete" || info.operation == "uninstall") {
        return Err("Finish installation first.".into());
    }
    if launch {
        write(&setup, &[("Action", "launch")]).map_err(error)?;
    } else {
        let _ = write(&setup, &[("Action", "cancel")]);
    }
    window.app_handle().exit(0);
    Ok(())
}
#[tauri::command]
fn installer_minimize(window: tauri::WebviewWindow) -> Result<(), String> {
    local(&window).map_err(error)?;
    window.minimize().map_err(|e| e.to_string())
}
pub fn report_startup_error(directory: &Path, error: &anyhow::Error) {
    let result = (|| -> Result<()> {
        let directory = std::fs::canonicalize(directory)?;
        let executable = std::env::current_exe()?;
        let parent = executable.parent().context("Invalid installer location")?;
        ensure!(
            directory == std::fs::canonicalize(parent)?,
            "Invalid installer location"
        );
        let message: String = format!("{error:#}")
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .take(800)
            .collect();
        std::fs::write(
            directory.join("startup-error.ini"),
            encode_ini(&[("Error", &message)])?,
        )?;
        Ok(())
    })();
    let _ = result;
}

pub fn run(directory: &Path, preview: bool) -> Result<()> {
    if preview {
        ensure!(
            cfg!(debug_assertions),
            "Installer preview is unavailable in production"
        );
    }
    let directory = std::fs::canonicalize(directory)?;
    if !preview {
        let executable = std::env::current_exe()?;
        let parent = executable.parent().context("Invalid installer location")?;
        ensure!(
            directory == std::fs::canonicalize(parent)?,
            "Installer state must accompany its executable"
        );
    }
    let config = decode_ini(&std::fs::read(directory.join("config.ini"))?)?;
    ensure!(
        config
            .get("Operation")
            .is_none_or(|v| matches!(v.as_str(), "install" | "uninstall")),
        "Invalid setup operation"
    );
    let setup = Setup {
        directory,
        preview,
        config,
        lock: Mutex::new(()),
        phase: Mutex::new("ready".into()),
    };
    snapshot(&setup)?;
    std::fs::write(
        setup.directory.join("ui.ini"),
        encode_ini(&[("PID", &std::process::id().to_string())])?,
    )?;
    tauri::Builder::default()
        .manage(setup)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            installer_info,
            installer_folder,
            installer_space,
            installer_begin,
            installer_open_policy,
            installer_close,
            installer_minimize
        ])
        .setup(|app| {
            let data = app.state::<Setup>().directory.join("webview");
            crate::paths::ensure_directory(&data)
                .context("Could not prepare the installer WebView data folder")?;
            tauri::WebviewWindowBuilder::new(
                app,
                "installer",
                tauri::WebviewUrl::App("installer.html".into()),
            )
            .title("Tia Launcher Setup")
            .data_directory(crate::paths::user_path(&data))
            .inner_size(774.0, 506.0)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .center()
            .devtools(false)
            .on_navigation(|url| {
                url.path() == "/installer.html"
                    && ((url.scheme() == "tauri" && url.host_str() == Some("localhost"))
                        || (url.scheme() == "http" && url.host_str() == Some("tauri.localhost"))
                        || (cfg!(debug_assertions)
                            && url.scheme() == "http"
                            && url.host_str() == Some("127.0.0.1")
                            && url.port() == Some(1420)))
            })
            .build()?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let setup = window.state::<Setup>();
                if snapshot(&setup).is_ok_and(|info| info.phase == "installing") {
                    api.prevent_close();
                } else {
                    let _ = write(&setup, &[("Action", "cancel")]);
                }
            }
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
