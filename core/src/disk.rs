//! Escribir y borrar en el disco aunque haya otros programas por medio.

use std::{fs, io, io::Write, path::Path, thread, time::Duration};

use anyhow::{Context, Result};

/// Escribe entero o nada: un corte a medias no deja el archivo roto.
pub fn write(file: &Path, content: &[u8]) -> Result<()> {
    let dir = file.parent().context("ruta sin carpeta")?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(content)?;
    let temp = temp.into_temp_path();
    insist(|| fs::rename(&temp, file)).with_context(|| format!("No se puede escribir {}", file.display()))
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
