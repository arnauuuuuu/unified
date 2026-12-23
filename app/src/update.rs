//! Versiones nuevas: mira si hay una, la descarga, la instala y vuelve a abrir Unified.
//!
//! Solo se instala lo que lleva nuestra firma. La clave pública va en `tauri.conf.json`; la
//! privada es un secreto del repositorio, y con ella firma `instaladores.yml`.

use std::{io::ErrorKind, sync::Mutex, time::Duration};

use anyhow::Result;
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, State, utils::platform::bundle_type};
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use tokio::sync::Notify;
use unified_core::engine::Engine;

use crate::{Answer, explain, markdown};

/// La versión nueva que se ha encontrado, y el aviso para dejar de descargarla.
#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Update>>,
    cancel: Notify,
}

#[derive(Serialize)]
pub struct Release {
    version: String,
    /// Qué cambia, ya en HTML.
    notes: Option<String>,
}

/// Por qué no se ha actualizado. Si todo va bien no hay respuesta: Unified se cierra.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotUpdated {
    /// Cuántas IA están trabajando. No se paran sin preguntar.
    Busy(usize),
    Cancelled,
}

/// La versión nueva, si la hay.
#[tauri::command]
pub async fn find_update(app: AppHandle, updates: State<'_, Updates>) -> Answer<Option<Release>> {
    let update = look(&app).await.map_err(explain)?;
    let release = update.as_ref().map(|update| Release {
        version: update.version.clone(),
        notes: update.body.as_deref().map(markdown::to_html),
    });
    *updates.found.lock().unwrap() = update;
    Ok(release)
}

async fn look(app: &AppHandle) -> Result<Option<Update>> {
    // Lo recién compilado no se puede actualizar: no lo ha puesto ningún instalador.
    if tauri::is_dev() || bundle_type().is_none() {
        return Ok(None);
    }
    let mut updater = app.updater_builder().timeout(Duration::from_secs(20));
    // Para probar una versión antes de publicarla. También tiene que ir firmada.
    if let Ok(url) = std::env::var("UNIFIED_UPDATES") {
        updater = updater.endpoints(vec![url.parse()?])?;
    }
    #[cfg(windows)]
    {
        updater = updater.on_before_exit(yield_foreground);
    }
    Ok(updater.build()?.check().await?)
}

/// Al cerrarse Unified, Windows pone delante otra ventana, y lo que se abra después sale detrás.
/// Si Unified estaba delante, deja que el instalador y la Unified nueva también se pongan.
#[cfg(windows)]
fn yield_foreground() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    // SAFETY: solo recibe un número.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Descarga la versión encontrada y la instala. Con `stop`, aunque haya IA trabajando.
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    engine: State<'_, Engine>,
    updates: State<'_, Updates>,
    stop: bool,
) -> Answer<NotUpdated> {
    let working = engine.working();
    if working > 0 && !stop {
        return Ok(NotUpdated::Busy(working));
    }
    let update = updates.found.lock().unwrap().clone().ok_or("Ya no hay ninguna versión nueva.")?;
    let mut done = 0;
    let progress = |bytes, total| {
        done += bytes;
        let _ = app.emit("update", json!({ "done": done, "total": total }));
    };
    let package = tokio::select! {
        package = update.download(progress, || ()) => package.map_err(|problem| match problem {
            Error::Reqwest(_) | Error::Network(_) => "No se ha podido descargar. ¿Tienes conexión?",
            _ => "Lo que se ha descargado no lleva la firma de Unified, así que no se ha instalado.",
        })?,
        () = updates.cancel.notified() => return Ok(NotUpdated::Cancelled),
    };
    let _ = app.emit("update", json!({ "installing": true }));
    // En Windows no se vuelve de instalar: el instalador cierra Unified y lo abre al acabar.
    if cfg!(windows) {
        engine.shutdown().await;
    }
    let install = tauri::async_runtime::spawn_blocking(move || update.install(package));
    install.await.unwrap_or_else(|crash| Err(crash.into())).map_err(|problem| match problem {
        Error::PackageInstallFailed => {
            "No se ha podido instalar. Puede que falte la contraseña, o que tu sistema esté instalando otra cosa."
                .to_owned()
        }
        Error::Io(problem) if cfg!(target_os = "macos") && problem.kind() == ErrorKind::PermissionDenied => {
            "macOS no ha dejado cambiar la app. Si te ha pedido la contraseña, hace falta; si no, da permiso a \
             Unified en Ajustes del Sistema → Privacidad y seguridad → Gestión de apps."
                .to_owned()
        }
        _ => format!("No se ha podido instalar: {problem}"),
    })?;
    engine.shutdown().await;
    app.restart()
}

/// Deja de descargar. Lo que ya se esté instalando sigue.
#[tauri::command]
pub async fn cancel_update(updates: State<'_, Updates>) -> Answer<()> {
    updates.cancel.notify_waiters();
    Ok(())
}
