//! Motor de Unified: hace trabajar a varias IA a la vez sobre el mismo proyecto.
//!
//! No sabe nada de la ventana. Recibe órdenes a través de [`engine::Engine`] y
//! avisa de todo lo que pasa con [`engine::Event`].

mod acp;
pub mod agent;
mod claude;
mod codex;
pub mod diff;
mod disk;
pub mod engine;
mod gate;
pub mod job;
mod live;
pub mod local;
mod looks;
pub mod mirror;
pub mod models;
mod process;
mod prompts;
pub mod settings;
pub mod tools;
mod turn;
#[cfg(windows)]
mod windows;

/// En Windows, evita que cada programa que lanzamos abra una consola negra.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hide_window(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    command
}
