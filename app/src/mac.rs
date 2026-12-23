//! El menú del Mac, en español.

use tauri::{
    App, Manager,
    menu::{Menu, MenuItem, PredefinedMenuItem as Item, Submenu},
};

pub fn set_menu(app: &App) -> tauri::Result<()> {
    let line = Item::separator(app)?;
    // El «Salir» del sistema acaba de golpe, sin preguntar si hay una IA trabajando.
    let quit = MenuItem::with_id(app, "quit", "Salir de Unified", true, Some("Cmd+Q"))?;
    app.on_menu_event(|app, event| {
        if event.id() == "quit" {
            match app.get_webview_window("main") {
                Some(window) => drop(window.close()),
                None => app.exit(0),
            }
        }
    });

    let unified = Submenu::with_items(
        app,
        "Unified",
        true,
        &[
            &Item::about(app, Some("Acerca de Unified"), None)?,
            &line,
            &Item::hide(app, Some("Ocultar Unified"))?,
            &Item::hide_others(app, Some("Ocultar otros"))?,
            &Item::show_all(app, Some("Mostrar todo"))?,
            &line,
            &quit,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edición",
        true,
        &[
            &Item::undo(app, Some("Deshacer"))?,
            &Item::redo(app, Some("Rehacer"))?,
            &line,
            &Item::cut(app, Some("Cortar"))?,
            &Item::copy(app, Some("Copiar"))?,
            &Item::paste(app, Some("Pegar"))?,
            &Item::select_all(app, Some("Seleccionar todo"))?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Ventana",
        true,
        &[
            &Item::minimize(app, Some("Minimizar"))?,
            &Item::fullscreen(app, Some("Pantalla completa"))?,
            &line,
            &Item::close_window(app, Some("Cerrar"))?,
        ],
    )?;
    app.set_menu(Menu::with_items(app, &[&unified, &edit, &window])?)?;
    Ok(())
}
