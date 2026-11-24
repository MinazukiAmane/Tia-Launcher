#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    tia_launcher::windows_update::run()
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    let mut arguments = std::env::args_os().skip(1);
    let action = arguments.next();
    let request = arguments.next().filter(|_| arguments.next().is_none());
    anyhow::ensure!(
        action.is_some_and(|value| value == "--install-signed-package"),
        "Start the updater from Tia Launcher."
    );
    let request = request.ok_or_else(|| anyhow::anyhow!("Missing package request"))?;
    tia_launcher::package_update::privileged_install(std::path::Path::new(&request))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {}
