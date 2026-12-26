//! El menú del Mac, en el idioma de la interfaz.

use tauri::{
    AppHandle, Manager,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem as Item, Submenu},
};

use crate::tr;

pub fn on_menu(app: &AppHandle, event: MenuEvent) {
    if event.id() == "quit" {
        match app.get_webview_window("main") {
            Some(window) => drop(window.close()),
            None => app.exit(0),
        }
    }
}

pub fn set_menu(app: &AppHandle) -> tauri::Result<()> {
    let line = Item::separator(app)?;
    // El «Salir» del sistema acaba de golpe, sin preguntar si hay una IA trabajando.
    let quit = MenuItem::with_id(app, "quit", tr("Salir de Unified", "Quit Unified"), true, Some("Cmd+Q"))?;
    let unified = Submenu::with_items(
        app,
        "Unified",
        true,
        &[
            &Item::about(app, Some(tr("Acerca de Unified", "About Unified")), None)?,
            &line,
            &Item::hide(app, Some(tr("Ocultar Unified", "Hide Unified")))?,
            &Item::hide_others(app, Some(tr("Ocultar otros", "Hide Others")))?,
            &Item::show_all(app, Some(tr("Mostrar todo", "Show All")))?,
            &line,
            &quit,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        tr("Edición", "Edit"),
        true,
        &[
            &Item::undo(app, Some(tr("Deshacer", "Undo")))?,
            &Item::redo(app, Some(tr("Rehacer", "Redo")))?,
            &line,
            &Item::cut(app, Some(tr("Cortar", "Cut")))?,
            &Item::copy(app, Some(tr("Copiar", "Copy")))?,
            &Item::paste(app, Some(tr("Pegar", "Paste")))?,
            &Item::select_all(app, Some(tr("Seleccionar todo", "Select All")))?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        tr("Ventana", "Window"),
        true,
        &[
            &Item::minimize(app, Some(tr("Minimizar", "Minimize")))?,
            &Item::fullscreen(app, Some(tr("Pantalla completa", "Full Screen")))?,
            &line,
            &Item::close_window(app, Some(tr("Cerrar", "Close")))?,
        ],
    )?;
    app.set_menu(Menu::with_items(app, &[&unified, &edit, &window])?)?;
    Ok(())
}
