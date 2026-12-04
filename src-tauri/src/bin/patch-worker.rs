#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == tia_launcher::windows_game_library::PREPARE_ARGUMENT)
    {
        return tia_launcher::windows_game_library::prepare();
    }
    anyhow::ensure!(
        std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == "--patch-worker"),
        "The patch worker must be started by Tia Launcher."
    );
    tia_launcher::game::patch_worker::run()
}
