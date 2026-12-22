//! Las dos IA y lo que tienen en común: cómo se lanzan y qué cuentan mientras trabajan.
//!
//! Cada una se maneja con su programa oficial (Claude Code y Codex) sin modificar
//! y con la sesión que el usuario ya tiene iniciada. Unified nunca ve credenciales.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
};
use tokio_util::sync::CancellationToken;

use crate::{claude, codex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Claude,
    /// GPT se maneja a través de Codex, el programa oficial de OpenAI.
    Gpt,
}

impl Agent {
    pub const ALL: [Agent; 2] = [Agent::Claude, Agent::Gpt];

    pub fn other(self) -> Agent {
        match self {
            Agent::Claude => Agent::Gpt,
            Agent::Gpt => Agent::Claude,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Gpt => "GPT",
        }
    }

    /// Nombre del programa que hay que tener instalado.
    pub fn program(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Gpt => "codex",
        }
    }
}

/// Qué puede hacer la IA en una ejecución.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Solo mirar: para repartir tareas y para revisar.
    ReadOnly,
    /// Editar su copia y ejecutar comandos. Lo arriesgado pasa por la revisión
    /// automática que trae cada programa.
    Work,
}

/// Una ejecución: un mensaje a una IA hasta que termina de responder.
#[derive(Debug, Clone)]
pub struct Run {
    pub agent: Agent,
    pub program: PathBuf,
    /// PATH con el que se lanza, para que encuentre `node`, `npm`, `cargo`…
    pub path: OsString,
    pub cwd: PathBuf,
    pub prompt: String,
    pub access: Access,
    /// Conversación que se retoma. `None` empieza una nueva.
    pub session: Option<String>,
    pub model: Option<String>,
    /// Si se indica, la respuesta final es JSON con esta forma.
    pub schema: Option<Value>,
}

/// Lo que va contando una IA mientras trabaja.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Session(String),
    Message(String),
    Action(Action),
    Notice(String),
    /// Aviso pasajero: cada uno sustituye al anterior.
    Retrying(String),
}

/// Algo que hace la IA además de escribir: leer, editar, ejecutar…
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    #[serde(skip)]
    pub key: String,
    pub kind: ActionKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    pub state: ActionState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    Read,
    Edit,
    Command,
    Search,
    Web,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionState {
    Running,
    Done,
    Failed,
    /// No se le permitió hacerlo.
    Blocked,
}

/// Cómo acaba una ejecución que sale bien.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Finished {
    pub message: String,
    pub structured: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub kind: FailureKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    NotInstalled,
    LoggedOut,
    UsageLimit,
    Outdated,
    Stopped,
    /// La cuenta no tiene el modo automático de Claude. Se resuelve solo, ver [`run`].
    NoAutoMode,
    Other,
}

impl Failure {
    pub fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }

    fn stopped() -> Self {
        Self::new(FailureKind::Stopped, "Lo has parado tú.")
    }
}

/// Traduce lo que escribe cada programa a [`Update`].
pub(crate) trait Parser: Send {
    fn line(&mut self, event: &Value) -> Result<Vec<Update>, Failure>;
    /// Cómo ha acabado, o `None` si el programa se cerró sin decirlo.
    fn end(&mut self) -> Option<Result<Finished, Failure>>;
}

/// Ejecuta `run` hasta el final o hasta que se cancele `stop`.
pub async fn run(
    run: &Run,
    stop: &CancellationToken,
    on: &mut (dyn FnMut(Update) + Send),
) -> Result<Finished, Failure> {
    match attempt(run, true, stop, on).await {
        Err(failure) if failure.kind == FailureKind::NoAutoMode => {
            on(Update::Notice(failure.message));
            attempt(run, false, stop, on).await
        }
        result => result,
    }
}

async fn attempt(
    run: &Run,
    auto: bool,
    stop: &CancellationToken,
    on: &mut (dyn FnMut(Update) + Send),
) -> Result<Finished, Failure> {
    let other = |e: &dyn std::fmt::Display| Failure::new(FailureKind::Other, e.to_string());

    // Codex lee el esquema de un archivo; se borra solo al acabar.
    let schema_file = match (&run.schema, run.agent) {
        (Some(schema), Agent::Gpt) => {
            let file = tempfile::NamedTempFile::new().map_err(|e| other(&e))?;
            std::fs::write(file.path(), schema.to_string()).map_err(|e| other(&e))?;
            Some(file)
        }
        _ => None,
    };
    let (args, mut parser): (Vec<OsString>, Box<dyn Parser>) = match run.agent {
        Agent::Claude => (claude::args(run, auto), Box::new(claude::Events::new(run, auto))),
        Agent::Gpt => {
            (codex::args(run, schema_file.as_ref().map(|f| f.path())), Box::new(codex::Events::new(run)))
        }
    };

    let mut child = spawn(run, &args).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Failure::new(
            FailureKind::NotInstalled,
            format!("No encuentro el programa `{}`.", run.agent.program()),
        ),
        _ => other(&e),
    })?;

    #[cfg(unix)]
    let pid = child.id();

    // El mensaje va por la entrada estándar: sin límite de tamaño ni líos de comillas.
    let mut stdin = child.stdin.take().expect("stdin");
    let prompt = run.prompt.clone();
    tokio::spawn(async move {
        let _ = stdin.write_all(prompt.as_bytes()).await;
    });
    let mut stderr = child.stderr.take().expect("stderr");
    let errors = tokio::spawn(async move {
        let mut all = Vec::new();
        let _ = stderr.read_to_end(&mut all).await;
        String::from_utf8_lossy(&all).into_owned()
    });

    let mut lines = BufReader::new(child.stdout.take().expect("stdout")).lines();
    let mut exited = false;
    loop {
        // Si el programa ya ha salido, lo que quede por leer llega enseguida. Sin este
        // límite, un proceso que haya dejado abierto detrás nos tendría esperando.
        let patience = if exited { Duration::from_secs(1) } else { Duration::MAX };
        tokio::select! {
            biased;
            _ = stop.cancelled() => {
                terminate(&mut child).await;
                return Err(Failure::stopped());
            }
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
                    match parser.line(&event) {
                        Ok(updates) => updates.into_iter().for_each(&mut *on),
                        Err(failure) => {
                            terminate(&mut child).await;
                            return Err(failure);
                        }
                    }
                }
                _ => break,
            },
            _ = child.wait(), if !exited => exited = true,
            _ = tokio::time::sleep(patience) => break,
        }
    }

    tokio::select! {
        _ = stop.cancelled() => {
            terminate(&mut child).await;
            return Err(Failure::stopped());
        }
        _ = child.wait() => {}
    }
    // Que no se quede en marcha un servidor que haya olvidado parar.
    #[cfg(unix)]
    if let Some(pid) = pid {
        signal_tree(pid, false);
    }
    match parser.end() {
        Some(result) => result,
        None => {
            let errors = tokio::time::timeout(Duration::from_secs(1), errors).await;
            Err(explain(run.agent, errors.ok().and_then(|e| e.ok()).unwrap_or_default().trim()))
        }
    }
}

fn spawn(run: &Run, args: &[OsString]) -> std::io::Result<Child> {
    let mut command = Command::new(&run.program);
    command
        .args(args)
        .current_dir(&run.cwd)
        .env("PATH", &run.path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Grupo propio, para poder parar también lo que lance la IA (servidores, tests…).
    #[cfg(unix)]
    command.process_group(0);
    // Si Unified muere de golpe, que no se quede trabajando sola. Vale porque la lanza un
    // hilo que dura tanto como el programa.
    #[cfg(target_os = "linux")]
    // SAFETY: prctl solo cambia un ajuste del proceso recién creado.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    #[cfg(windows)]
    command.creation_flags(crate::CREATE_NO_WINDOW);
    command.spawn()
}

/// Para el programa y todo lo que haya lanzado: primero por las buenas.
async fn terminate(child: &mut Child) {
    let Some(pid) = child.id() else { return };
    signal_tree(pid, false);
    let _ = tokio::time::timeout(Duration::from_secs(4), child.wait()).await;
    // Aunque el programa haya salido, lo que lanzó puede seguir ahí.
    tokio::time::sleep(Duration::from_millis(200)).await;
    signal_tree(pid, true);
    let _ = child.wait().await;
}

#[cfg(unix)]
fn signal_tree(pid: u32, force: bool) {
    let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
    // SAFETY: killpg solo envía una señal; el grupo es el que creamos en `spawn`.
    unsafe { libc::killpg(pid as libc::pid_t, signal) };
}

#[cfg(windows)]
fn signal_tree(pid: u32, _force: bool) {
    let mut command = std::process::Command::new("taskkill");
    command.args(["/PID", &pid.to_string(), "/T", "/F"]);
    let _ = crate::hide_window(&mut command).output();
}

/// Explica un cierre inesperado a partir de lo que dejó en la salida de errores.
fn explain(agent: Agent, errors: &str) -> Failure {
    if errors.contains("unknown option") || errors.contains("unexpected argument") {
        return Failure::new(
            FailureKind::Outdated,
            format!("Tu versión de `{}` es antigua para Unified. Actualízala.", agent.program()),
        );
    }
    if let Some(kind) = classify(errors) {
        return Failure::new(kind, errors);
    }
    let detail = errors.lines().last().unwrap_or("sin más detalles");
    Failure::new(FailureKind::Other, format!("`{}` se cerró sin acabar: {detail}", agent.program()))
}

/// Reconoce por el texto los dos fallos que el usuario puede arreglar.
pub(crate) fn classify(message: &str) -> Option<FailureKind> {
    let text = message.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["usage limit", "rate limit", "hit your", "limit reached", "quota"]) {
        Some(FailureKind::UsageLimit)
    } else if has(&["not logged in", "/login", "codex login", "authenticat", "401 unauthorized"]) {
        Some(FailureKind::LoggedOut)
    } else {
        None
    }
}

/// Ruta tal como la vería el usuario: relativa a la copia de trabajo.
pub(crate) fn relative(path: &str, cwd: &Path) -> String {
    let path = Path::new(path);
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

/// Recorta por el principio: en la salida de un comando importa el final.
pub(crate) fn tail(text: &str, max: usize) -> String {
    let text = text.trim_end();
    match text.char_indices().rev().nth(max) {
        Some((cut, c)) => format!("…{}", &text[cut + c.len_utf8()..]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_los_fallos_que_el_usuario_puede_arreglar() {
        let limit = "You’ve hit your usage limit. Upgrade to Pro or try again at Dec 23rd.";
        assert_eq!(classify(limit), Some(FailureKind::UsageLimit));
        let logged_out = "Error: Not logged in. Run `codex login` or set CODEX_API_KEY.";
        assert_eq!(classify(logged_out), Some(FailureKind::LoggedOut));
        assert_eq!(classify("error: no such file"), None);
        let old = explain(Agent::Gpt, "error: unexpected argument '--approve-for-me' found");
        assert_eq!(old.kind, FailureKind::Outdated);
    }

    #[test]
    fn recorta_sin_romper_caracteres() {
        assert_eq!(tail("corto\n", 10), "corto");
        assert_eq!(tail("ñandú con acentó", 6), "…acentó");
    }
}
