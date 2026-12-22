//! Lo que en Windows hay que pedirle directamente al sistema.

use std::{
    ffi::OsString,
    io, mem,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    },
    ptr,
};

use windows_sys::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        },
    },
    core::{PCWSTR, w},
};

/// Un proceso y todos los que lance. Al soltarlo, el sistema los cierra; y lo suelta él mismo
/// si Unified desaparece.
pub struct Job {
    _handle: OwnedHandle,
}

impl Job {
    pub fn new(process: RawHandle) -> io::Result<Self> {
        // SAFETY: el identificador es nuevo y solo lo tiene `OwnedHandle`; los límites son una
        // estructura sin punteros en la que cero significa "sin límite".
        unsafe {
            let handle = CreateJobObjectW(ptr::null(), ptr::null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(handle);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let (kind, size) = (JobObjectExtendedLimitInformation, mem::size_of_val(&limits) as u32);
            let ok = SetInformationJobObject(handle.as_raw_handle(), kind, (&raw const limits).cast(), size)
                != 0
                && AssignProcessToJobObject(handle.as_raw_handle(), process) != 0;
            if ok { Ok(Self { _handle: handle }) } else { Err(io::Error::last_os_error()) }
        }
    }
}

/// El PATH que tendría una terminal abierta ahora mismo: el del equipo y el del usuario. El de
/// Unified es el de cuando se abrió, y no se entera de lo que se instale después.
pub fn current_path() -> [OsString; 2] {
    let machine = w!("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment");
    [(HKEY_LOCAL_MACHINE, machine), (HKEY_CURRENT_USER, w!("Environment"))]
        .map(|(root, key)| registry_text(root, key, w!("Path")).unwrap_or_default())
}

/// Lee un texto del registro, con las variables como `%USERPROFILE%` ya sustituidas.
fn registry_text(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<OsString> {
    let mut text = vec![0u16; 32 * 1024]; // Una variable de entorno no puede ser más larga.
    let mut size = mem::size_of_val(&text[..]) as u32;
    let (kind, buffer) = (ptr::null_mut(), text.as_mut_ptr().cast());
    // SAFETY: `size` es lo que mide de verdad `buffer`, y los dos duran más que la llamada.
    let result = unsafe { RegGetValueW(root, key, name, RRF_RT_REG_SZ, kind, buffer, &mut size) };
    let end = text.iter().position(|unit| *unit == 0).filter(|_| result == ERROR_SUCCESS)?;
    Some(OsString::from_wide(&text[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_el_path_del_equipo_ya_sin_variables() {
        let machine = current_path()[0].to_string_lossy().to_lowercase();
        assert!(machine.contains("system32") && !machine.contains('%'), "{machine}");
    }
}
