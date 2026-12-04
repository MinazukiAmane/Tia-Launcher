pub mod cipher;
#[cfg(feature = "desktop")]
pub mod desktop;
pub mod keystore;
pub mod legacy_key;
pub mod manifest;
pub mod migration;
pub mod paths;
pub mod store;

#[cfg(debug_assertions)]
pub mod migration_probe;

pub mod game;

pub mod media;

pub mod feeds;

#[cfg(feature = "desktop")]
pub mod native_update;

pub mod uninstall;

#[cfg(feature = "desktop")]
pub mod overlay;

pub mod uninstall_data;

pub mod preferences;

#[cfg(feature = "desktop")]
pub mod startup_ack;

#[cfg(any(windows, target_os = "linux"))]
pub mod package_update;
#[cfg(windows)]
pub mod windows_update;
#[cfg(all(windows, any(feature = "desktop", feature = "patch-worker")))]
pub mod windows_game_library;

pub mod system_package;

#[cfg(target_os = "linux")]
pub mod bridge_package;

#[cfg(target_os = "linux")]
pub mod video_stream;

pub mod media_source;

pub mod installation;

pub mod bridge_ops;
#[cfg(unix)]
pub mod unix_update;

pub mod placement;
#[cfg(all(target_os="linux",feature="desktop"))]
pub mod overlay_linux;

pub mod installer;
#[cfg(feature = "desktop")]
pub mod installer_desktop;
