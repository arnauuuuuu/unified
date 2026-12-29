//! La ventana: pasa las órdenes de la interfaz al motor y sus avisos a la interfaz.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
mod mac;
mod markdown;
mod update;

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, State, UserAttentionType, WebviewWindow, WebviewWindowBuilder,
    Window, WindowEvent,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use unified_core::{
    agent::Agent,
    diff::FileDiff,
    engine::{Check, Engine},
    job::{JobInfo, Task},
    local::{self, Local},
    mirror::{Apply, Stamp, Trial},
    settings::Settings,
    tools::Tools,
};

fn main() {
    #[cfg(target_os = "linux")]
    avoid_blank_window();
    let app = tauri::Builder::default()
        // Tiene que ir el primero. Si Unified ya está abierto, enseña esa ventana y aquí se acaba.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_window(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Updates::default())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            {
                app.on_menu_event(mac::on_menu);
                mac::set_menu(app.handle())?;
            }
            let handle = app.handle().clone();
            match open_engine(handle.clone()) {
                Ok(engine) => {
                    app.manage(engine);
                    let config = &app.config().app.windows[0];
                    let _window = WebviewWindowBuilder::from_config(app, config)?.build()?;
                    #[cfg(target_os = "linux")]
                    reload_after_crash(&_window)?;
                }
                Err(e) => fatal(&handle, &format!("{e:#}")),
            }
            #[cfg(unix)]
            tauri::async_runtime::spawn(exit_on_signal(handle));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && let Some(engine) = window.try_state::<Engine>()
                && engine.working() > 0
            {
                api.prevent_close();
                confirm_close(window, engine.working(), engine.checking());
            }
        })
        .invoke_handler(tauri::generate_handler![
            start,
            speak,
            locate_tools,
            detect_tools,
            ask_models,
            local_models,
            save_settings,
            open_project,
            job,
            send,
            start_plan,
            use_all,
            drop_plan,
            stop,
            review,
            fix,
            resolve,
            retry,
            diff,
            trial,
            deliver,
            check,
            stop_check,
            review_diff,
            handoff,
            cancel_stages,
            apply,
            undo,
            discard,
            remove,
            notify,
            rename,
            relocate,
            open_link,
            open_folder,
            update::find_update,
            update::install_update,
            update::cancel_update,
        ])
        .build(tauri::generate_context!())
        .expect("no se ha podido abrir la ventana");

    app.run(|app, event| match event {
        // Antes de salir se para a las IA y se acaba de escribir lo que esté a medias. Sin bloquear
        // la ventana, que la necesitan para avisar.
        RunEvent::ExitRequested { api, .. } => {
            static CLOSING: AtomicBool = AtomicBool::new(false);
            if let Some(engine) = app.try_state::<Engine>()
                && (engine.working() > 0 || engine.writing())
                && !CLOSING.load(Ordering::SeqCst)
            {
                api.prevent_exit();
                let (app, engine) = (app.clone(), engine.inner().clone());
                tauri::async_runtime::spawn(async move {
                    engine.shutdown().await;
                    // Si a estas alturas algo no acaba, es que no va a acabar.
                    CLOSING.store(true, Ordering::SeqCst);
                    app.exit(0);
                });
            }
        }
        // El Dock no devuelve por sí solo una ventana minimizada.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_window(app),
        _ => {}
    });
}

/// Con los controladores de NVIDIA la ventana puede salir en blanco o ni abrirse. Así se arregla
/// según Tauri: <https://v2.tauri.app/develop/debug/linux-graphics/>
#[cfg(target_os = "linux")]
fn avoid_blank_window() {
    const FIX: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    if Path::new("/proc/driver/nvidia/version").exists() && std::env::var_os(FIX).is_none() {
        // SAFETY: todavía no hay más hilos, así que nadie está leyendo las variables.
        unsafe { std::env::set_var(FIX, "1") };
    }
}

/// Con algunos controladores gráficos se cae el proceso que dibuja la ventana, y se quedaría en
/// blanco. Se vuelve a cargar, que es lo que hace Tauri en Mac; las IA siguen a lo suyo.
#[cfg(target_os = "linux")]
fn reload_after_crash(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use std::{
        cell::Cell,
        time::{Duration, Instant},
    };
    use webkit2gtk::WebViewExt;

    window.with_webview(|webview| {
        let last = Cell::new(None::<Instant>);
        webview.inner().connect_web_process_terminated(move |page, _| {
            let last = last.replace(Some(Instant::now()));
            // Si se cae nada más cargarla, insistir no lo arregla.
            if last.is_none_or(|last| last.elapsed() > Duration::from_secs(5)) {
                page.reload();
            }
        });
    })
}

fn open_engine(app: AppHandle) -> Result<Engine> {
    let data = match std::env::var_os("UNIFIED_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::home_dir().context("No encuentro tu carpeta personal.")?.join(".unified"),
    };
    let dialogs = app.clone();
    let engine = Engine::open(data, move |event| {
        // Nada de preguntar aquí a la ventana: puede estar esperando al motor, que no contesta
        // hasta que esto vuelve, y se quedarían los dos parados.
        let _ = app.emit("engine", to_view(&event));
    })?;
    engine.set_command_approval(Box::new(move |request, reply| {
        let (agent, folder) = (request.agent.name(), request.folder.display());
        let (program, args) = (request.program.display(), &request.args);
        let message = if ENGLISH.load(Ordering::Relaxed) {
            format!(
                "{agent} wants to run a command with your permissions. It can access files outside the copy, use the network and run code from the project. Its output will be sent to the local model.\n\nFolder: {folder}\nProgram: {program}\nArguments (including the program): {args}"
            )
        } else {
            format!(
                "{agent} solicita ejecutar una orden con tus permisos. Puede acceder a archivos fuera de la copia, usar la red y ejecutar código del proyecto. La salida se enviará al modelo local.\n\nCarpeta: {folder}\nPrograma: {program}\nArgumentos (incluido el programa): {args}"
            )
        };
        dialogs
            .dialog()
            .message(message)
            .title(tr("¿Permitir este comando una vez?", "Allow this command once?"))
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                tr("Ejecutar una vez", "Run once").into(),
                tr("Denegar", "Deny").into(),
            ))
            .show(move |allowed| {
                let _ = reply.send(allowed);
            });
    }));
    Ok(engine)
}

/// Trae la ventana delante, aunque esté minimizada.
fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn fatal(app: &AppHandle, message: &str) {
    let dialog =
        app.dialog().message(message).title("Unified no puede abrirse").kind(MessageDialogKind::Error);
    let app = app.clone();
    dialog.show(move |_| app.exit(1));
}

/// Si la interfaz está en inglés. Lo dice ella al abrirse: es quien sabe lo que ha elegido el usuario.
static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Para lo poco que enseña el sistema y no la interfaz.
fn tr(spanish: &'static str, english: &'static str) -> &'static str {
    if ENGLISH.load(Ordering::Relaxed) { english } else { spanish }
}

fn confirm_close(window: &Window, working: usize, checking: bool) {
    let app = window.app_handle().clone();
    let message = match working {
        _ if checking => tr(
            "Hay una prueba en curso. Al cerrar se detendrán la prueba y las IA que estén trabajando.",
            "A test is running. Closing stops the test and any agents that are working.",
        ),
        1 => tr(
            "Hay una IA trabajando. Si cierras, se para; lo que lleve hecho se conserva.",
            "An agent is working. If you close now, it stops; its work so far is kept.",
        ),
        _ => tr(
            "Hay varias IA trabajando. Si cierras, se paran; lo que lleven hecho se conserva.",
            "Several agents are working. If you close now, they stop; their work so far is kept.",
        ),
    };
    window
        .dialog()
        .message(message)
        .title(tr("¿Cerrar Unified?", "Close Unified?"))
        .parent(window)
        .buttons(MessageDialogButtons::OkCancelCustom(
            tr("Parar y cerrar", "Stop and close").into(),
            tr("Seguir", "Keep working").into(),
        ))
        .show(move |close| {
            if close {
                app.exit(0);
            }
        });
}

/// Ctrl+C en la terminal o cerrar la sesión del sistema: salir parando antes a las IA.
#[cfg(unix)]
async fn exit_on_signal(app: AppHandle) {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut interrupt), Ok(mut terminate), Ok(mut hangup)) =
        (signal(SignalKind::interrupt()), signal(SignalKind::terminate()), signal(SignalKind::hangup()))
    else {
        return;
    };
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
        _ = hangup.recv() => {}
    }
    app.exit(0);
}

/// Añade a los mensajes su versión en HTML.
fn to_view(value: &impl Serialize) -> Value {
    fn walk(value: &mut Value) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(walk),
            Value::Object(fields) => {
                if matches!(fields.get("type").and_then(Value::as_str), Some("message" | "review"))
                    && let Some(text) = fields.get("text").and_then(Value::as_str)
                {
                    let html = markdown::to_html(text);
                    fields.insert("html".into(), html.into());
                }
                for key in ["entry", "entries"] {
                    fields.get_mut(key).into_iter().for_each(walk);
                }
            }
            _ => {}
        }
    }
    let mut value = serde_json::to_value(value).unwrap_or_default();
    walk(&mut value);
    value
}

// --- Órdenes de la interfaz --------------------------------------------------------------
// Son asíncronas aunque no esperen a nada: así no paran la ventana mientras se atienden.

type Answer<T> = Result<T, String>;

fn explain(e: anyhow::Error) -> String {
    format!("{e:#}")
}

#[derive(Serialize)]
struct Project {
    path: PathBuf,
    name: String,
    jobs: Vec<JobInfo>,
}

fn view_project(engine: &Engine, path: PathBuf) -> Project {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into());
    Project { name, jobs: engine.jobs(&path), path }
}

#[tauri::command]
async fn start(app: AppHandle, engine: State<'_, Engine>) -> Answer<Value> {
    let settings = engine.settings();
    let project = settings.last_project.clone().filter(|path| path.is_dir());
    let project = project.map(|path| view_project(&engine, path));
    let (models, projects) = (engine.models(), engine.projects());
    let missing: Vec<_> = projects.iter().filter(|path| !path.is_dir()).cloned().collect();
    let version = &app.package_info().version;
    Ok(json!({
        "version": version,
        "settings": settings,
        "models": models,
        "project": project,
        "projects": projects,
        "missing": missing,
        "warnings": engine.warnings(),
    }))
}

/// En qué idioma está la interfaz.
#[tauri::command]
async fn speak(app: AppHandle, language: String) -> Answer<()> {
    let english = language == "en";
    if ENGLISH.swap(english, Ordering::Relaxed) != english {
        #[cfg(target_os = "macos")]
        mac::set_menu(&app).map_err(|e| e.to_string())?;
    }
    let _ = app;
    Ok(())
}

#[tauri::command]
async fn locate_tools(engine: State<'_, Engine>) -> Answer<Tools> {
    Ok(engine.locate_tools().await)
}

#[tauri::command]
async fn detect_tools(engine: State<'_, Engine>) -> Answer<Tools> {
    Ok(engine.detect_tools().await)
}

#[tauri::command]
async fn ask_models(engine: State<'_, Engine>) -> Answer<()> {
    engine.ask_models();
    Ok(())
}

/// Los modelos de IA local que hay en `url`; sin ella, en este ordenador.
#[tauri::command]
async fn local_models(url: Option<String>) -> Vec<Local> {
    local::models(url.as_deref()).await
}

#[tauri::command]
async fn save_settings(engine: State<'_, Engine>, settings: Settings) -> Answer<()> {
    engine.save_settings(settings).map_err(explain)
}

async fn pick_folder(window: &WebviewWindow, title: &str) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    window.dialog().file().set_title(title).set_parent(window).pick_folder(move |folder| {
        let _ = tx.send(folder);
    });
    rx.await.ok().flatten().and_then(|folder| folder.into_path().ok())
}

/// Sin `path`, pregunta qué carpeta abrir. Devuelve `null` si el usuario se arrepiente.
#[tauri::command]
async fn open_project(
    window: WebviewWindow,
    engine: State<'_, Engine>,
    path: Option<PathBuf>,
    title: String,
) -> Answer<Option<Project>> {
    let path = match path {
        Some(path) => path,
        None => match pick_folder(&window, &title).await {
            Some(path) => path,
            None => return Ok(None),
        },
    };
    let path = engine.open_project(&path).map_err(explain)?;
    Ok(Some(view_project(&engine, path)))
}

#[tauri::command]
async fn job(engine: State<'_, Engine>, id: String) -> Answer<Value> {
    engine.job(&id).map(|job| to_view(&job)).map_err(explain)
}

#[tauri::command]
async fn send(
    engine: State<'_, Engine>,
    project: PathBuf,
    job: Option<String>,
    agents: Vec<Agent>,
    split: bool,
    text: String,
) -> Answer<String> {
    engine.send(&project, job.as_deref(), &agents, split, &text).map_err(explain)
}

#[tauri::command]
async fn start_plan(engine: State<'_, Engine>, id: String, tasks: Vec<Task>) -> Answer<()> {
    engine.start_plan(&id, tasks).map_err(explain)
}

#[tauri::command]
async fn use_all(engine: State<'_, Engine>, id: String) -> Answer<()> {
    engine.use_all(&id).map_err(explain)
}

#[tauri::command]
async fn drop_plan(engine: State<'_, Engine>, id: String) -> Answer<()> {
    engine.drop_plan(&id).map_err(explain)
}

#[tauri::command]
async fn stop(engine: State<'_, Engine>, id: String, agent: Option<Agent>) -> Answer<()> {
    engine.stop(&id, agent);
    Ok(())
}

#[tauri::command]
async fn review(engine: State<'_, Engine>, id: String, author: Agent, reviewer: Agent) -> Answer<()> {
    engine.review(&id, author, reviewer).map_err(explain)
}

#[tauri::command]
async fn fix(engine: State<'_, Engine>, id: String, entry: u64) -> Answer<()> {
    engine.fix(&id, entry).map_err(explain)
}

#[tauri::command]
async fn resolve(engine: State<'_, Engine>, id: String, agent: Agent) -> Answer<()> {
    engine.resolve(&id, agent).map_err(explain)
}

#[tauri::command]
async fn retry(engine: State<'_, Engine>, id: String, agent: Agent, to: Option<Agent>) -> Answer<()> {
    engine.retry(&id, agent, to).map_err(explain)
}

#[tauri::command]
async fn diff(
    engine: State<'_, Engine>,
    id: String,
    agent: Agent,
    entry: Option<u64>,
) -> Answer<Vec<FileDiff>> {
    engine.diff(&id, agent, entry).await.map_err(explain)
}

#[tauri::command]
async fn trial(engine: State<'_, Engine>, id: String, agents: Vec<Agent>) -> Answer<Trial> {
    engine.trial(&id, &agents).await.map_err(explain)
}

#[tauri::command]
async fn deliver(engine: State<'_, Engine>, id: String, stamp: Stamp) -> Answer<Apply> {
    engine.deliver(&id, stamp).await.map_err(explain)
}

#[tauri::command]
async fn check(
    window: WebviewWindow,
    engine: State<'_, Engine>,
    id: String,
    stamp: Stamp,
    command: String,
    baseline: bool,
    shared: bool,
) -> Answer<Check> {
    let project = engine.job(&id).map_err(explain)?.info.project;
    let place = if baseline {
        tr(
            "Se ejecutará en una copia temporal del proyecto actual",
            "It will run in a temporary copy of the current project",
        )
    } else {
        tr(
            "Se ejecutará en una copia temporal de la propuesta",
            "It will run in a temporary copy of the proposal",
        )
    };
    let warning = tr(
        "con tus permisos. El programa puede acceder a otros archivos y a internet. Solo continúa si confías en el código.",
        "with your permissions. The program can access other files and the internet. Continue only if you trust the code.",
    );
    let message = format!("{}\n\n{command}\n\n{place}, {warning}", project.display());
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .dialog()
        .message(message)
        .title(tr("¿Ejecutar esta prueba?", "Run this test?"))
        .parent(&window)
        .buttons(MessageDialogButtons::OkCancelCustom(
            tr("Ejecutar", "Run").into(),
            tr("Cancelar", "Cancel").into(),
        ))
        .show(move |ok| {
            let _ = tx.send(ok);
        });
    if !rx.await.unwrap_or(false) {
        return Err("Prueba cancelada.".into());
    }
    engine.check(&id, stamp, &command, baseline, shared).await.map_err(explain)
}

#[tauri::command]
async fn stop_check(engine: State<'_, Engine>, id: String) -> Answer<()> {
    engine.stop_check(&id);
    Ok(())
}

#[tauri::command]
async fn handoff(engine: State<'_, Engine>, id: String, agent: Agent, to: Agent) -> Answer<()> {
    engine.handoff(&id, agent, to).await.map_err(explain)
}

#[tauri::command]
async fn cancel_stages(engine: State<'_, Engine>, id: String) -> Answer<()> {
    engine.cancel_stages(&id).map_err(explain)
}

#[tauri::command]
async fn review_diff(engine: State<'_, Engine>, id: String, entry: u64) -> Answer<Vec<FileDiff>> {
    engine.review_diff(&id, entry).await.map_err(explain)
}

#[tauri::command]
async fn apply(engine: State<'_, Engine>, id: String, agent: Agent) -> Answer<Apply> {
    engine.apply(&id, agent).await.map_err(explain)
}

#[tauri::command]
async fn undo(engine: State<'_, Engine>, id: String, entry: u64) -> Answer<Apply> {
    engine.undo(&id, entry).await.map_err(explain)
}

#[tauri::command]
async fn discard(engine: State<'_, Engine>, id: String, agent: Agent) -> Answer<()> {
    engine.discard(&id, agent).await.map_err(explain)
}

#[tauri::command]
async fn remove(engine: State<'_, Engine>, id: String) -> Answer<()> {
    engine.remove(&id).await.map_err(explain)
}

/// Si el usuario está en otra ventana, le avisa: con el icono y, si quiere, con una notificación.
#[tauri::command]
async fn notify(
    app: AppHandle,
    window: WebviewWindow,
    title: String,
    body: String,
    show: bool,
) -> Answer<()> {
    if window.is_focused().unwrap_or(true) {
        return Ok(());
    }
    let _ = window.request_user_attention(Some(UserAttentionType::Informational));
    if show {
        app.notification().builder().title(title).body(body).show().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn rename(engine: State<'_, Engine>, id: String, title: String) -> Answer<()> {
    engine.rename(&id, &title).map_err(explain)
}

/// El usuario ha movido un proyecto: pregunta dónde está ahora. `null` si se arrepiente.
#[tauri::command]
async fn relocate(
    window: WebviewWindow,
    engine: State<'_, Engine>,
    from: PathBuf,
    title: String,
) -> Answer<Option<Project>> {
    let Some(to) = pick_folder(&window, &title).await else { return Ok(None) };
    let path = engine.relocate(&from, &to).await.map_err(explain)?;
    Ok(Some(view_project(&engine, path)))
}

#[tauri::command]
async fn open_link(app: AppHandle, url: String) -> Answer<()> {
    if !markdown::is_web(&url.as_str().into()) {
        return Err("Solo se abren enlaces web.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Abre en el explorador de archivos el proyecto o la copia de una IA.
#[tauri::command]
async fn open_folder(app: AppHandle, engine: State<'_, Engine>, id: String, agent: Agent) -> Answer<()> {
    let job = engine.job(&id).map_err(explain)?;
    let workspace = job.info.lanes[agent].workspace.as_ref().ok_or("Todavía no tiene copia.")?;
    let dir: &Path = &workspace.dir;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}
