//! Escribir y borrar en el disco aunque haya otros programas por medio.

use std::{fs, io, io::Write, path::Path, thread, time::Duration};

use anyhow::{Context, Result};

/// Escribe entero o nada: un corte a medias no deja el archivo roto.
/// Espera a que esté en el disco: si se va la luz, queda lo nuevo o lo de antes, nunca un archivo vacío.
pub fn write(file: &Path, content: &[u8]) -> Result<()> {
    replace(file, content, true)
}

/// Igual, sin esperar al disco. Para lo que se guarda muy a menudo.
pub fn write_soon(file: &Path, content: &[u8]) -> Result<()> {
    replace(file, content, false)
}

fn replace(file: &Path, content: &[u8], wait: bool) -> Result<()> {
    let dir = file.parent().context("ruta sin carpeta")?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(content)?;
    if wait {
        temp.as_file().sync_all()?;
    }
    let temp = temp.into_temp_path();
    insist(|| fs::rename(&temp, file)).with_context(|| format!("No se puede escribir {}", file.display()))
}

/// Lo que guarda Unified es solo para su dueño: lleva copias de proyectos y conversaciones.
pub fn make_private(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let _ = dir;
    Ok(())
}

/// Borra una carpeta con todo lo que tenga, sin entrar en los enlaces. Vale que ya no exista.
pub fn remove_dir(dir: &Path) -> Result<()> {
    match insist(|| fs::remove_dir_all(dir)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e).with_context(|| {
            format!("No se puede borrar {}. ¿La tienes abierta en otro programa?", dir.display())
        }),
        _ => Ok(()),
    }
}

/// En Windows no se puede tocar un archivo que otro tenga abierto, y el antivirus, el indexador
/// o un programa que se está cerrando los sueltan enseguida: basta con insistir un poco.
fn insist<T>(work: impl Fn() -> io::Result<T>) -> io::Result<T> {
    const BUSY: [i32; 4] = [5, 32, 33, 145];
    for wait in [10, 20, 40, 80, 160, 320, 640] {
        match work() {
            Err(e) if cfg!(windows) && e.raw_os_error().is_some_and(|code| BUSY.contains(&code)) => {
                thread::sleep(Duration::from_millis(wait));
            }
            result => return result,
        }
    }
    work()
}
