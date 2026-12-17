use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Mutex;

pub const RELEASES_PAGE_URL: &str = "https://github.com/RomeuDM/GravadorPP/releases/latest";

#[derive(Default)]
pub struct UpdaterState(pub Mutex<Option<Update>>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub available: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: Option<String>,
    pub is_portable: bool,
    pub download_page_url: String,
}

pub fn is_portable_execution() -> bool {
    let Ok(exe_path) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe_path.parent() else {
        return false;
    };
    // Instalador NSIS cria uninstall.exe na mesma pasta do GravadorPP.exe
    let has_uninstaller = dir.join("uninstall.exe").exists();
    if has_uninstaller {
        return false;
    }
    let dir_low = dir.to_string_lossy().to_ascii_lowercase();
    let in_program_dir = dir_low.contains("\\program files") || dir_low.contains("\\appdata\\local\\");
    !in_program_dir
}

pub async fn check_for_update(
    app: &AppHandle,
    upd_state: &UpdaterState,
) -> Result<AppUpdateInfo, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let is_portable = is_portable_execution();

    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| format!("Falha ao inicializar verificador de atualizações: {e}"))?;

    let update_opt = updater
        .check()
        .await
        .map_err(|e| format!("Não foi possível verificar atualizações: {e}"))?;

    if let Some(update) = update_opt {
        let info = AppUpdateInfo {
            available: true,
            current_version,
            latest_version: Some(update.version.clone()),
            notes: update.body.clone(),
            is_portable,
            download_page_url: RELEASES_PAGE_URL.to_string(),
        };
        *upd_state.0.lock().await = Some(update);
        Ok(info)
    } else {
        *upd_state.0.lock().await = None;
        Ok(AppUpdateInfo {
            available: false,
            current_version,
            latest_version: None,
            notes: None,
            is_portable,
            download_page_url: RELEASES_PAGE_URL.to_string(),
        })
    }
}

pub async fn download_and_install_pending(
    app: &AppHandle,
    upd_state: &UpdaterState,
) -> Result<(), String> {
    let update = {
        let mut guard = upd_state.0.lock().await;
        guard.take()
    };

    let update = match update {
        Some(u) => u,
        None => {
            let updater = app
                .updater_builder()
                .timeout(Duration::from_secs(10))
                .build()
                .map_err(|e| format!("Falha ao preparar atualização: {e}"))?;
            updater
                .check()
                .await
                .map_err(|e| format!("Falha ao buscar atualização: {e}"))?
                .ok_or_else(|| "Nenhuma atualização pendente encontrada.".to_string())?
        }
    };

    let mut downloaded: u64 = 0;
    let app_prog = app.clone();
    let app_done = app.clone();

    update
        .download_and_install(
            move |chunk_len, content_len| {
                downloaded = downloaded.saturating_add(chunk_len as u64);
                let percent = content_len
                    .filter(|&tot| tot > 0)
                    .map(|tot| ((downloaded as f64 / tot as f64) * 100.0).round().clamp(1.0, 99.0) as u8)
                    .unwrap_or(50);
                let _ = app_prog.emit(
                    "app_update_progress",
                    serde_json::json!({
                        "stage": "downloading",
                        "downloaded": downloaded,
                        "total": content_len,
                        "percent": percent
                    }),
                );
            },
            move || {
                let _ = app_done.emit(
                    "app_update_progress",
                    serde_json::json!({
                        "stage": "installing",
                        "percent": 100
                    }),
                );
            },
        )
        .await
        .map_err(|e| format!("Erro ao baixar/instalar atualização: {e}"))?;

    app.restart();
}
