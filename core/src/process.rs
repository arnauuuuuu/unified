//! Programas que se paran con todo lo que hayan lanzado.
//!
//! Una IA lanza servidores, pruebas y otros programas. Cuando acaba, cuando se la para o cuando
//! Unified muere de golpe, no puede quedar nada suelto: seguiría gastando y tocando archivos.

use std::{io, time::Duration};

use tokio::process::{Child, Command};

pub struct Process {
    pub child: Child,
    family: Family,
}

impl Process {
    #[cfg(unix)]
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        let family = Family::new()?;
        let child = command.process_group(family.id()).kill_on_drop(true).spawn()?;
        Ok(Self { child, family })
    }

    #[cfg(windows)]
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        let child = command.creation_flags(crate::CREATE_NO_WINDOW).kill_on_drop(true).spawn()?;
        let family = Family::new(child.raw_handle().ok_or(io::ErrorKind::NotFound)?)?;
        Ok(Self { child, family })
    }

    /// Lo para todo, y vuelve cuando ha acabado. Para que acabe solo, basta con soltarlo.
    pub async fn stop(self) {
        let Self { mut child, family } = self;
        #[cfg(windows)]
        drop(family);
        #[cfg(unix)]
        family.signal(libc::SIGTERM); // Primero por las buenas.
        let _ = tokio::time::timeout(Duration::from_secs(4), child.wait()).await;
        // Aunque el programa haya salido, a lo que lanzó le puede faltar un poco.
        tokio::time::sleep(Duration::from_millis(200)).await;
        #[cfg(unix)]
        family.signal(libc::SIGKILL);
        let _ = child.wait().await;
    }
}

#[cfg(windows)]
use crate::windows::Job as Family;

/// Un grupo de procesos con un vigilante delante. El vigilante no hace más que esperar a que se
/// cierre una tubería que solo tiene Unified, y eso pasa siempre, se cierre como se cierre.
#[cfg(unix)]
struct Family {
    guard: Child,
}

#[cfg(unix)]
impl Family {
    fn new() -> io::Result<Self> {
        let script = "trap '' TERM; read end; kill -TERM 0; sleep 4; kill -KILL 0";
        let mut guard = Command::new("/bin/sh");
        guard.args(["-c", script]).process_group(0).stdin(std::process::Stdio::piped());
        guard.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        Ok(Self { guard: guard.spawn()? })
    }

    fn id(&self) -> libc::pid_t {
        self.guard.id().map_or(0, |id| id as libc::pid_t)
    }

    fn signal(&self, signal: libc::c_int) {
        // SAFETY: killpg solo envía una señal, y el grupo es el del vigilante, que sigue ahí.
        unsafe { libc::killpg(self.id(), signal) };
    }
}
