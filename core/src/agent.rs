//! Las IA y lo que tienen en común: cómo se lanzan y qué cuentan mientras trabajan.
//!
//! Las seis de terminal se manejan con su programa oficial, sin modificar y con la sesión que el
//! usuario ya tiene iniciada. Unified nunca ve credenciales.

use std::{
    ffi::{OsStr, OsString},
    ops::{Index, IndexMut},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{ChildStderr, Command},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use crate::{acp, claude, codex, models::Level, process::Process};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Agent {
    Claude,
    /// GPT se maneja a través de Codex, el programa oficial de OpenAI.
    Gpt,
    /// Gemini, a través de Antigravity, el de Google.
    Gemini,
    Grok,
    Kimi,
    /// Mistral, a través de Vibe.
    Mistral,
    Local1,
    Local2,
    Local(u32),
}

impl From<Agent> for String {
    fn from(agent: Agent) -> String {
        agent.id()
    }
}
impl TryFrom<String> for Agent {
    type Error = String;
    fn try_from(id: String) -> Result<Self, String> {
        if let Some(agent) = Self::ALL.into_iter().find(|a| a.id() == id) {
            return Ok(agent);
        }
        if let Some(n) = id.strip_prefix("local").and_then(|s| s.parse::<u32>().ok())
            && n >= 3
            && id == format!("local{n}")
        {
            return Ok(Self::Local(n));
        }
        Err(format!("IA desconocida: {id}"))
    }
}

impl Agent {
    pub const ALL: [Agent; 8] = [
        Agent::Claude,
        Agent::Gpt,
        Agent::Gemini,
        Agent::Grok,
        Agent::Kimi,
        Agent::Mistral,
        Agent::Local1,
        Agent::Local2,
    ];

    pub fn is_local(self) -> bool {
        matches!(self, Self::Local1 | Self::Local2 | Self::Local(_))
    }

    pub const CLI: [Agent; 6] =
        [Agent::Claude, Agent::Gpt, Agent::Gemini, Agent::Grok, Agent::Kimi, Agent::Mistral];

    pub fn name(self) -> String {
        match self {
            Agent::Claude => "Claude",
            Agent::Gpt => "GPT",
            Agent::Gemini => "Gemini",
            Agent::Grok => "Grok",
            Agent::Kimi => "Kimi",
            Agent::Mistral => "Mistral",
            Agent::Local1 => "Local1",
            Agent::Local2 => "Local2",
            Agent::Local(n) => return format!("Local{n}"),
        }
        .into()
    }

    /// Como sale en los archivos guardados y en las respuestas en JSON.
    pub fn id(self) -> String {
        self.name().to_lowercase()
    }

    /// Nombre del programa que hay que tener instalado.
    pub fn program(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Gpt => "codex",
            Agent::Gemini => "agy",
            Agent::Grok => "grok",
            Agent::Kimi => "kimi",
            Agent::Mistral => "vibe-acp",
            Agent::Local1 | Agent::Local2 | Agent::Local(_) => "servidor local",
        }
    }
}

/// Una cosa por cada IA. En los archivos van sueltas, cada una con su nombre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, bound(deserialize = "Each<T>: Default, T: serde::de::DeserializeOwned + Default"))]
pub struct Each<T> {
    pub claude: T,
    pub gpt: T,
    pub gemini: T,
    pub grok: T,
    pub kimi: T,
    pub mistral: T,
    pub local1: T,
    pub local2: T,
    #[serde(flatten, deserialize_with = "extra_locals")]
    pub extra: std::collections::BTreeMap<Agent, T>,
    #[serde(skip)]
    pub(crate) empty: T,
}

// Each también se aplana dentro de ajustes y encargos. Ignora los campos ajenos.
fn extra_locals<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> Result<std::collections::BTreeMap<Agent, T>, D::Error> {
    let fields = std::collections::BTreeMap::<String, Value>::deserialize(d)?;
    let mut extra = std::collections::BTreeMap::new();
    for (name, value) in fields {
        if let Ok(agent @ Agent::Local(_)) = Agent::try_from(name) {
            extra.insert(agent, serde_json::from_value(value).map_err(serde::de::Error::custom)?);
        }
    }
    Ok(extra)
}

impl<T> Each<T> {
    pub fn new(mut one: impl FnMut(Agent) -> T) -> Self
    where
        T: Default,
    {
        Self {
            claude: one(Agent::Claude),
            gpt: one(Agent::Gpt),
            gemini: one(Agent::Gemini),
            grok: one(Agent::Grok),
            kimi: one(Agent::Kimi),
            mistral: one(Agent::Mistral),
            local1: one(Agent::Local1),
            local2: one(Agent::Local2),
            extra: Default::default(),
            empty: T::default(),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (Agent, &T)> {
        Agent::ALL
            .into_iter()
            .map(|agent| (agent, &self[agent]))
            .chain(self.extra.iter().map(|(a, v)| (*a, v)))
    }
}

impl<T> Index<Agent> for Each<T> {
    type Output = T;

    fn index(&self, agent: Agent) -> &T {
        match agent {
            Agent::Claude => &self.claude,
            Agent::Gpt => &self.gpt,
            Agent::Gemini => &self.gemini,
            Agent::Grok => &self.grok,
            Agent::Kimi => &self.kimi,
            Agent::Mistral => &self.mistral,
            Agent::Local1 => &self.local1,
            Agent::Local2 => &self.local2,
            Agent::Local(_) => self.extra.get(&agent).unwrap_or(&self.empty),
        }
    }
}

impl<T: Default> IndexMut<Agent> for Each<T> {
    fn index_mut(&mut self, agent: Agent) -> &mut T {
        match agent {
            Agent::Claude => &mut self.claude,
            Agent::Gpt => &mut self.gpt,
            Agent::Gemini => &mut self.gemini,
            Agent::Grok => &mut self.grok,
            Agent::Kimi => &mut self.kimi,
            Agent::Mistral => &mut self.mistral,
            Agent::Local1 => &mut self.local1,
            Agent::Local2 => &mut self.local2,
            Agent::Local(_) => self.extra.entry(agent).or_default(),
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
    /// `None`: el que tenga puesto su programa.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Si se indica, la respuesta final es JSON con esta forma.
    pub schema: Option<Value>,
}

/// Lo que va contando una IA mientras trabaja.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Session(String),
    Preview(String),
    Message(String),
    Action(Action),
    Notice(String),
    /// Aviso pasajero: cada uno sustituye al anterior.
    Retrying(String),
    /// Con qué trabaja su programa si no se le dice nada, por si el usuario lo ha cambiado allí.
    Own(String, Level),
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
    /// El programa ya no tiene la conversación que se quería retomar. Se empieza otra.
    Forgotten,
    Other,
}

impl Failure {
    pub fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }

    pub(crate) fn stopped() -> Self {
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
    if !matches!(run.agent, Agent::Claude | Agent::Gpt) {
        return acp::run(run, stop, on).await;
    }
    match attempt(run, true, stop, on).await {
        Err(failure) if failure.kind == FailureKind::NoAutoMode => {
            on(Update::Notice(failure.message));
            attempt(run, false, stop, on).await
        }
        result => result,
    }
}

pub(crate) async fn attempt(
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
        Agent::Gpt => {
            (codex::args(run, schema_file.as_ref().map(|f| f.path())), Box::new(codex::Events::new(run)))
        }
        _ => (claude::args(run, auto), Box::new(claude::Events::new(run, auto))),
    };

    let mut process = spawn(run, &args, &[])?;
    let child = &mut process.child;

    // El mensaje va por la entrada estándar: sin límite de tamaño ni líos de comillas.
    let mut stdin = child.stdin.take().expect("stdin");
    let prompt = run.prompt.clone();
    tokio::spawn(async move {
        let _ = stdin.write_all(prompt.as_bytes()).await;
    });
    let errors = collect(child.stderr.take().expect("stderr"));

    let mut lines = BufReader::new(child.stdout.take().expect("stdout")).split(b'\n');
    let mut exited = false;
    loop {
        // Si el programa ya ha salido, lo que quede por leer llega enseguida. Sin este
        // límite, un proceso que haya dejado abierto detrás nos tendría esperando.
        let patience = if exited { Duration::from_secs(1) } else { Duration::MAX };
        tokio::select! {
            biased;
            _ = stop.cancelled() => {
                process.stop().await;
                return Err(Failure::stopped());
            }
            line = lines.next_segment() => match line {
                Ok(Some(line)) => {
                    let line = String::from_utf8_lossy(&line);
                    let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
                    match parser.line(&event) {
                        Ok(updates) => updates.into_iter().for_each(&mut *on),
                        Err(failure) => {
                            process.stop().await;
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
            process.stop().await;
            return Err(Failure::stopped());
        }
        _ = child.wait() => {}
    }
    drop(process); // Con él se van los servidores que haya olvidado parar.
    match parser.end() {
        Some(result) => result,
        None => Err(explain(run.agent, errors).await),
    }
}

pub(crate) fn spawn(run: &Run, args: &[impl AsRef<OsStr>], env: &[(&str, &str)]) -> Result<Process, Failure> {
    let mut command = Command::new(&run.program);
    command.args(args).current_dir(&run.cwd).env("PATH", &run.path).envs(env.iter().copied());
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    Process::spawn(&mut command).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Failure::new(
            FailureKind::NotInstalled,
            format!("No encuentro el programa `{}`.", run.agent.program()),
        ),
        _ => Failure::new(FailureKind::Other, e.to_string()),
    })
}

/// Va leyendo la salida de errores, que si se llena para al programa.
pub(crate) fn collect(mut stderr: ChildStderr) -> JoinHandle<String> {
    tokio::spawn(async move {
        // Un CLI persistente puede escribir diagnósticos durante muchos turnos.
        let mut recent = Vec::new();
        let mut buf = [0; 8192];
        while let Ok(n) = stderr.read(&mut buf).await {
            if n == 0 {
                break;
            }
            recent.extend_from_slice(&buf[..n]);
            if recent.len() > 128 * 1024 {
                recent.drain(..recent.len() - 64 * 1024);
            }
        }
        String::from_utf8_lossy(&recent).into_owned()
    })
}

/// Explica un cierre inesperado a partir de lo que dejó en la salida de errores.
pub(crate) async fn explain(agent: Agent, errors: JoinHandle<String>) -> Failure {
    let errors = tokio::time::timeout(Duration::from_secs(1), errors).await;
    closed(agent, errors.ok().and_then(|e| e.ok()).unwrap_or_default().trim())
}

fn closed(agent: Agent, errors: &str) -> Failure {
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

/// Reconoce por el texto los fallos que el usuario puede arreglar y las conversaciones perdidas.
pub(crate) fn classify(message: &str) -> Option<FailureKind> {
    let text = message.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["usage limit", "rate limit", "hit your", "limit reached", "quota", "resource_exhausted"]) {
        Some(FailureKind::UsageLimit)
    } else if has(&["not logged in", "/login", "codex login", "authenticat", "401 unauthorized"]) {
        Some(FailureKind::LoggedOut)
    } else if has(&["no conversation found with session id", "no rollout found for thread id"])
        || (text.contains(" is archived") && has(&["session ", "thread "]))
    {
        Some(FailureKind::Forgotten)
    } else {
        None
    }
}

/// El JSON de una respuesta, aunque venga metido entre texto.
pub(crate) fn find_json(text: &str) -> Option<Value> {
    serde_json::from_str(text.get(text.find('{')?..=text.rfind('}')?)?).ok()
}

/// Ruta tal como la vería el usuario: relativa a la copia, y escrita como las escribe git.
pub(crate) fn relative(path: &str, cwd: &Path) -> String {
    let path = dunce::simplified(Path::new(path));
    let path = path.strip_prefix(cwd).unwrap_or(path).display().to_string();
    if cfg!(windows) { path.replace('\\', "/") } else { path }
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
        // Claude Code 2.1.358 y Codex 0.180.0.
        for forgotten in [
            "No conversation found with session ID: 3f0c",
            "Error: thread/resume failed: no rollout found for thread id 01a2",
            "Error: session 01a2 is archived. Run `codex unarchive 01a2` first.",
        ] {
            assert_eq!(classify(forgotten), Some(FailureKind::Forgotten), "{forgotten}");
        }
        let old = closed(Agent::Gpt, "error: unexpected argument '--approve-for-me' found");
        assert_eq!(old.kind, FailureKind::Outdated);
    }

    #[test]
    fn recorta_sin_romper_caracteres() {
        assert_eq!(tail("corto\n", 10), "corto");
        assert_eq!(tail("ñandú con acentó", 6), "…acentó");
    }
}
