// Eifel Mastering Central - app entry point.
// The window (ui/, built from src/) loads catalog.json itself. Everything that touches the computer is a Rust command
// here; the work is done in installer.rs:
//   get_installed  - which catalog plug-ins are on disk, which version, installed by Central or not
//   install        - download, SHA-256 check, unpack, copy (one password / UAC prompt for the system folder),
//                    installed.json
//   install_many   - "Update all": several plug-ins, ONE password / UAC prompt for all of them
//   cancel_install - stops a running install before the copy step
//   remove_plugins - OPTIONS > Remove and Settings > Uninstall all (one password / UAC prompt)
// Progress goes to the window as "install-progress" events.
// Small questions in system.rs: running_daws (footer + warnings), system_info and open_feedback (opens ONLY
// Recky's feedback pages and GitHub's connect page in the browser).
// central_update: is there a newer Central? First Tauri's updater (signed update, latest.json in the release
// "central-update"; can install itself = central_install_update, feedback #14, 0.6.0), otherwise selfupdate.rs
// (release list, "Download" only).
// Feedback from inside Central (github.rs, 0.5.0): gh_status, gh_connect_start / _poll / _cancel, gh_disconnect,
// feedback_send, feedback_draft_load / _save / _clear (the draft lives in the app-data folder, never the token).

// Release builds on Windows: no extra console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod github;
mod installer;
mod selfupdate;
mod system;

use installer::{BatchResult, Env, InstallError, InstallRequest, InstallResult, InstalledInfo, PluginQuery, RemoveResult};
use std::path::PathBuf;
use tauri::{Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::UpdaterExt;

/// Mac: /Library/Audio/Plug-Ins and ~/Library/Audio/Plug-Ins.
#[cfg(not(windows))]
fn plugin_roots() -> Result<(PathBuf, PathBuf), String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("no home folder")?;
    Ok((PathBuf::from("/Library/Audio/Plug-Ins"), home.join("Library/Audio/Plug-Ins")))
}

/// Windows (VST3 standard): C:\Program Files\Common Files\VST3 and %LOCALAPPDATA%\Programs\Common\VST3.
/// Central installs into the first one (all DAWs scan it); the second is only scanned for copies found there.
#[cfg(windows)]
fn plugin_roots() -> Result<(PathBuf, PathBuf), String> {
    let common = ["CommonProgramW6432", "CommonProgramFiles"]
        .iter()
        .find_map(std::env::var_os)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Common Files"));
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).ok_or("no LOCALAPPDATA folder")?;
    Ok((common, local.join("Programs").join("Common")))
}

fn env_for(app: &tauri::AppHandle) -> Result<Env, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| format!("no app data folder: {e}"))?;
    let (system_root, user_root) = plugin_roots()?;
    Ok(Env {
        system_root,
        user_root,
        data_dir,
        temp_dir: std::env::temp_dir(),
        use_admin_prompt: true,
        native_copy: cfg!(windows),
    })
}

#[tauri::command]
async fn get_installed(app: tauri::AppHandle, plugins: Vec<PluginQuery>) -> Result<Vec<InstalledInfo>, String> {
    let env = env_for(&app)?;
    tauri::async_runtime::spawn_blocking(move || installer::get_installed(&env, &plugins))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install(app: tauri::AppHandle, request: InstallRequest) -> Result<InstallResult, InstallError> {
    let env = env_for(&app).map_err(InstallError::Failed)?;
    let emitter = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        installer::install(&env, &request, &|p| {
            let _ = emitter.emit("install-progress", p);
        })
    })
    .await
    .map_err(|e| InstallError::Failed(e.to_string()))?
}

#[tauri::command]
async fn install_many(app: tauri::AppHandle, requests: Vec<InstallRequest>) -> Result<BatchResult, InstallError> {
    let env = env_for(&app).map_err(InstallError::Failed)?;
    let emitter = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        installer::install_many(&env, &requests, &|p| {
            let _ = emitter.emit("install-progress", p);
        })
    })
    .await
    .map_err(|e| InstallError::Failed(e.to_string()))?
}

#[tauri::command]
fn cancel_install() {
    installer::cancel();
}

#[tauri::command]
async fn remove_plugins(app: tauri::AppHandle, plugins: Vec<PluginQuery>) -> Result<RemoveResult, InstallError> {
    let env = env_for(&app).map_err(InstallError::Failed)?;
    tauri::async_runtime::spawn_blocking(move || installer::remove(&env, &plugins))
        .await
        .map_err(|e| InstallError::Failed(e.to_string()))?
}

#[tauri::command]
async fn running_daws() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(system::running_daws).await.unwrap_or_default()
}

#[tauri::command]
async fn system_info() -> String {
    tauri::async_runtime::spawn_blocking(system::system_text).await.unwrap_or_default()
}

/// The update the updater found at start, kept for "Install now".
struct PendingUpdate(std::sync::Mutex<Option<tauri_plugin_updater::Update>>);

/// Newer Central? None = up to date / offline (quiet).
#[tauri::command]
async fn central_update(app: tauri::AppHandle) -> Option<selfupdate::CentralUpdate> {
    // 1. the updater: a signed update Central can install itself
    if let Ok(updater) = app.updater() {
        match updater.check().await {
            Ok(Some(u)) => {
                let info = selfupdate::CentralUpdate {
                    url: format!("{}{}", selfupdate::RELEASE_PAGE_PREFIX, u.version),
                    version: u.version.clone(),
                    asset: None,
                    can_install: true,
                };
                *app.state::<PendingUpdate>().0.lock().unwrap_or_else(|e| e.into_inner()) = Some(u);
                return Some(info);
            }
            Ok(None) => return None,
            Err(_) => {} // no latest.json (yet), offline ... -> the release list
        }
    }
    // 2. the release list: "Download" only
    let version = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || selfupdate::check(&version)).await.ok().flatten()
}

#[derive(Clone, serde::Serialize)]
struct UpdateProgress {
    phase: &'static str,
    done: u64,
    total: u64,
}

/// "Install now": downloads the signed update, checks the signature, replaces Central and starts it again.
/// Windows: the Setup runs by itself (no questions, no UAC - Central is installed for the user) and starts Central.
#[tauri::command]
async fn central_install_update(app: tauri::AppHandle) -> Result<(), String> {
    if installer::busy() {
        return Err("Central is still installing a plug-in. Try again when it is finished.".into());
    }
    let pending = app.state::<PendingUpdate>().0.lock().unwrap_or_else(|e| e.into_inner()).take();
    let update = match pending {
        Some(u) => u,
        None => app
            .updater()
            .map_err(|e| e.to_string())?
            .check()
            .await
            .map_err(|e| format!("No update found ({e})."))?
            .ok_or_else(|| "Central is up to date.".to_string())?,
    };
    let emitter = app.clone();
    let mut done: u64 = 0;
    let finished = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                let _ = emitter.emit("central-update-progress", UpdateProgress { phase: "download", done, total: total.unwrap_or(0) });
            },
            move || {
                let _ = finished.emit("central-update-progress", UpdateProgress { phase: "install", done: 0, total: 0 });
            },
        )
        .await
        .map_err(|e| {
            format!(
                "Central could not update itself ({e}). Use \"Download\" instead{}.",
                if cfg!(target_os = "macos") { " - and keep Central in your Applications folder" } else { "" }
            )
        })?;
    // Windows never gets here (the Setup takes over). Mac: start the new Central.
    app.restart()
}

// ---- feedback from inside Central (0.5.0) ----

#[tauri::command]
async fn gh_status() -> github::Status {
    tauri::async_runtime::spawn_blocking(|| github::status(&github::Keychain))
        .await
        .unwrap_or(github::Status { connected: false, login: None })
}

#[tauri::command]
async fn gh_connect_start() -> Result<github::DeviceStart, String> {
    tauri::async_runtime::spawn_blocking(|| github::device_start(&github::UreqHttp)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn gh_connect_poll() -> github::PollResult {
    tauri::async_runtime::spawn_blocking(|| github::device_poll(&github::UreqHttp, &github::Keychain))
        .await
        .unwrap_or_else(|e| github::PollResult::Failed { message: e.to_string() })
}

#[tauri::command]
fn gh_connect_cancel() {
    github::device_cancel();
}

#[tauri::command]
async fn gh_disconnect() {
    let _ = tauri::async_runtime::spawn_blocking(|| github::disconnect(&github::Keychain)).await;
}

#[tauri::command]
async fn feedback_send(app: tauri::AppHandle, entry: github::FeedbackEntry) -> Result<github::Sent, github::SendError> {
    let version = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        use github::FeedbackSender;
        let os = system::system_text();
        let meta = github::Meta { central_version: &version, os: &os };
        github::GitHubDirectSender { http: &github::UreqHttp, secrets: &github::Keychain }.send(&entry, &meta)
    })
    .await
    .map_err(|e| github::SendError::Failed { message: e.to_string() })?
}

fn draft_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("feedback-draft.json"))
}

/// The unsent report (JSON text from the window, screenshots included). Never the token.
#[tauri::command]
fn feedback_draft_load(app: tauri::AppHandle) -> Option<String> {
    std::fs::read_to_string(draft_path(&app).ok()?).ok()
}

#[tauri::command]
fn feedback_draft_save(app: tauri::AppHandle, draft: String) -> Result<(), String> {
    if draft.len() > 32 * 1024 * 1024 {
        return Err("The draft is too big.".into());
    }
    let path = draft_path(&app)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, draft).map_err(|e| e.to_string())
}

#[tauri::command]
fn feedback_draft_clear(app: tauri::AppHandle) {
    if let Ok(p) = draft_path(&app) {
        let _ = std::fs::remove_file(p);
    }
}

/// "Send feedback": opens the feedback form in the default browser. Only Recky's feedback address is accepted;
/// the window itself has no permission to open anything.
#[tauri::command]
fn open_feedback(app: tauri::AppHandle, url: String) -> Result<(), String> {
    if !system::is_openable_url(&url) {
        return Err("Central opens only its own feedback pages.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| format!("The browser could not be opened ({e})."))
}

fn main() {
    // Windows, system folder: Central starts itself once more with "Run as administrator" just to copy the
    // plug-ins ("--copy-plugins <plan.json>", see installer::run_copy_helper). That copy opens no window.
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.len() == 3 && args[1] == "--copy-plugins" {
        let code = match plugin_roots() {
            Ok((system_root, _)) => installer::run_copy_helper(&PathBuf::from(&args[2]), &[system_root.join("VST3")]),
            Err(_) => 1,
        };
        std::process::exit(code);
    }
    tauri::Builder::default()
        // no opener permission for the window (capabilities/default.json): only open_feedback above uses it
        .plugin(tauri_plugin_opener::init())
        // Central's own updates (0.6.0); public key + address in tauri.conf.json > plugins.updater
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(PendingUpdate(std::sync::Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![
            get_installed,
            install,
            install_many,
            cancel_install,
            remove_plugins,
            running_daws,
            system_info,
            open_feedback,
            central_update,
            central_install_update,
            gh_status,
            gh_connect_start,
            gh_connect_poll,
            gh_connect_cancel,
            gh_disconnect,
            feedback_send,
            feedback_draft_load,
            feedback_draft_save,
            feedback_draft_clear
        ])
        .run(tauri::generate_context!())
        .expect("error while running Eifel Mastering Central");
}
