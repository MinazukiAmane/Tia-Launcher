fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::build();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var_os("CARGO_FEATURE_PATCH_WORKER").is_some()
        && std::env::var_os("CARGO_FEATURE_DESKTOP").is_none()
    {
        println!("cargo:rerun-if-changed=icons/icon.ico");
        let mut resource = tauri_winres::WindowsResource::new();
        resource
            .set_icon("icons/icon.ico")
            .set("ProductName", "Tia Launcher");
        let binaries = if std::env::var_os("CARGO_FEATURE_WINDOWS_TOOLS").is_some() {
            &["tia-patch-worker", "tia-updater"][..]
        } else {
            &["tia-patch-worker"][..]
        };
        resource
            .compile_for(binaries)
            .expect("Compile Tia helper icons");
    }
}
