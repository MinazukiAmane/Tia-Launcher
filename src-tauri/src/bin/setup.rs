#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "setup/window.rs"]
mod window;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    use std::path::PathBuf;
    use tia_launcher::installer::{SetupConfig, encode_ini};

    let mut args = std::env::args_os().skip(1);
    ensure!(
        args.next()
            .as_deref()
            .is_some_and(|arg| arg == "--installer-ui"),
        "Invalid setup command"
    );
    let directory =
        PathBuf::from(args.next().context("Missing installer state")?).canonicalize()?;
    let executable = std::env::current_exe()?;
    ensure!(
        executable
            .parent()
            .context("Invalid installer location")?
            .canonicalize()?
            == directory,
        "Installer state must accompany its executable"
    );
    let result = (|| {
        let config = SetupConfig::decode(&std::fs::read(directory.join("config.ini"))?)?;
        window::run(&directory, config)
    })();
    if let Err(ref error) = result {
        let message: String = format!("{error:#}")
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .take(800)
            .collect();
        let _ = std::fs::write(
            directory.join("startup-error.ini"),
            encode_ini(&[("Error", &message)])?,
        );
    }
    result
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Tia Setup requires Windows.");
    std::process::exit(1);
}
