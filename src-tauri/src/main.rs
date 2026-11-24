#![cfg_attr(windows, windows_subsystem = "windows")]
fn main() {
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--launch-overlay") {
        if let Err(error) = tia_launcher::overlay_linux::run() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    let arguments: Vec<_> = std::env::args_os().collect();
    if arguments.get(1).is_some_and(|arg| arg == "--patch-worker") {
        if let Err(error) = tia_launcher::game::patch_worker::run() {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return;
    }
    if arguments
        .get(1)
        .is_some_and(|arg| arg == "--remove-tracked-games")
    {
        if let Err(error) = std::env::current_exe()
            .map_err(anyhow::Error::from)
            .and_then(|exe| tia_launcher::uninstall_data::remove_tracked_games(&exe))
        {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return;
    }
    if arguments.get(1).is_some_and(|arg| arg == "--installer-ui") {
        let result = arguments
            .get(2)
            .ok_or_else(|| anyhow::anyhow!("Missing installer state"))
            .and_then(|directory| {
                tia_launcher::installer_desktop::run(std::path::Path::new(directory), false)
            });
        if let Err(error) = result {
            if let Some(directory) = arguments.get(2) {
                tia_launcher::installer_desktop::report_startup_error(
                    std::path::Path::new(directory),
                    &error,
                );
            }
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(debug_assertions)]
    if arguments
        .get(1)
        .is_some_and(|arg| arg == "--installer-preview" || arg == "--uninstaller-preview")
    {
        let directory = tempfile::tempdir().expect("Installer preview folder");
        std::fs::write(
            directory.path().join("config.ini"),
            tia_launcher::installer::encode_ini(&[
                ("Version", env!("CARGO_PKG_VERSION")),
                ("Directory", r"C:\Program Files\Tia Launcher"),
                ("Scope", "all"),
                (
                    "Operation",
                    if arguments[1] == "--uninstaller-preview" {
                        "uninstall"
                    } else {
                        "install"
                    },
                ),
                ("Existing", "0"),
                ("RequiredKB", "300000"),
                ("Parent", "0"),
            ])
            .unwrap(),
        )
        .unwrap();
        if let Err(error) = tia_launcher::installer_desktop::run(directory.path(), true) {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return;
    }

    if arguments
        .get(1)
        .is_some_and(|arg| arg == "--cleanup-launcher-data")
    {
        let result = arguments
            .get(2)
            .ok_or_else(|| anyhow::anyhow!("Missing launcher data folder"))
            .and_then(|path| tia_launcher::uninstall_data::cleanup(std::path::Path::new(path)));
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1)
        }
        return;
    }
    #[cfg(target_os = "linux")]
    if arguments
        .get(1)
        .is_some_and(|arg| arg == "--install-signed-package")
    {
        let result = arguments
            .get(2)
            .ok_or_else(|| anyhow::anyhow!("Missing package request"))
            .and_then(|path| {
                tia_launcher::package_update::privileged_install(std::path::Path::new(path))
            });
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1)
        }
        return;
    }
    #[cfg(debug_assertions)]
    if std::env::args().any(|arg| arg == "--prepare-uninstall-test") {
        if let Err(error) = tia_launcher::migration_probe::prepare_uninstall_test() {
            eprintln!("{error}");
            std::process::exit(1)
        }
        return;
    }
    #[cfg(debug_assertions)]
    if std::env::args().any(|arg| arg == "--migration-check") {
        if let Err(error) = tia_launcher::migration_probe::run() {
            eprintln!("{error}");
            std::process::exit(1)
        }
        return;
    }
    tia_launcher::desktop::run();
}
