use tia_launcher::installer::{InstallRequest, decode_ini, validate_install_path};
#[test]
fn setup_requests_reject_ini_injection_and_root_installations() {
 for path in ["C:\\", "C:", "\\\\server\\share", "C:\\Tia\nAction=launch", "C:\\Tia\"", "/tmp/Tia"] {
  assert!(validate_install_path(path).is_err(), "{path}");
 }
 let request=InstallRequest{directory:"D:\\Games\\Tia Launcher".into(),language:"id".into()};
 let content=request.encode().unwrap();
 let ini=decode_ini(&content).unwrap();
 assert_eq!(ini["Action"],"install");assert_eq!(ini["Directory"],request.directory);assert_eq!(ini["Language"],"id");
 assert!(InstallRequest{directory:request.directory,language:"en\nAction=launch".into()}.encode().is_err());
}
#[test]
fn setup_protocol_accepts_unicode_paths_and_rejects_ambiguous_state() {
 let request=InstallRequest{directory:"D:\\ゲーム\\Tia Launcher".into(),language:"ja".into()};
 assert_eq!(decode_ini(&request.encode().unwrap()).unwrap()["Directory"],request.directory);
 assert!(decode_ini(b"[Setup]\nPhase=complete\nPhase=installing\n").is_err());
}
#[test]
fn setup_progress_cannot_return_to_ready_after_installation_starts() {
 use tia_launcher::installer::advance_phase;
 assert_eq!(advance_phase("installing",Some("ready")),"installing");
 assert_eq!(advance_phase("installing",None),"installing");
 assert_eq!(advance_phase("installing",Some("complete")),"complete");
 assert_eq!(advance_phase("complete",Some("ready")),"complete");
 assert_eq!(advance_phase("failed",Some("installing")),"failed");
}

#[test]
fn setup_accepts_apostrophes_in_existing_windows_user_folders() {
 assert!(validate_install_path("C:\\Users\\O'Neil\\Tia Launcher").is_ok());
}
