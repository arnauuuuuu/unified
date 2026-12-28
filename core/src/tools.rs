//! Qué programas hay instalados y si tienen la sesión iniciada.

use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    path::PathBuf,
    process::Stdio,
    sync::OnceLock,
    time::Duration,
};

use serde::Serialize;

use crate::{
    agent::{Agent, Each},
    settings::Settings,
};

#[derive(Debug, Clone, Default, Serialize)]
pub struct Tools {
    #[serde(flatten)]
    pub agents: Each<Tool>,
    /// Qué pasa con git, si pasa algo. Sin él no se pueden separar las copias.
    pub git_problem: Option<String>,
    /// PATH completo del usuario, no el recortado que reciben las apps de escritorio.
    #[serde(skip)]
    pub path: OsString,
}

impl Default for Each<Tool> {
    fn default() -> Self {
        Self::new(|_| Tool::default())
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Tool {
    pub state: ToolState,
    pub program: Option<PathBuf>,
    pub version: Option<String>,
    /// Va con una clave de API, que se paga por uso, y no con el plan del usuario.
    pub api_key: bool,
    /// Linux no le deja crear la zona protegida en la que trabaja: todo lo que intente le fallará.
    pub sandbox_blocked: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    #[default]
    Missing,
    /// Está, pero no se sabe si tiene la sesión iniciada.
    Unchecked,
    LoggedOut,
    Ready,
}

impl Tools {
    pub async fn detect(settings: &Settings) -> Self {
        Self::inspect(settings, user_path().await).await
    }

    pub(crate) async fn locate(settings: &Settings) -> Self {
        let path =
            if settings.team.iter().all(|a| a.is_local()) { known_path(None) } else { user_path().await };
        let mut quick = settings.clone();
        quick.team.clear();
        Self::inspect(&quick, path).await
    }

    pub(crate) async fn inspect(settings: &Settings, path: OsString) -> Self {
        let one = |agent| find(agent, settings, &path);
        let (claude, gpt, gemini, grok, kimi, mistral) = tokio::join!(
            one(Agent::Claude),
            one(Agent::Gpt),
            one(Agent::Gemini),
            one(Agent::Grok),
            one(Agent::Kimi),
            one(Agent::Mistral)
        );
        let git_problem = crate::mirror::check_git().err().map(|e| e.to_string());
        let local = || Tool { state: ToolState::Ready, ..Default::default() };
        Self {
            agents: Each {
                claude,
                gpt,
                gemini,
                grok,
                kimi,
                mistral,
                local1: local(),
                local2: local(),
                extra: settings.agents.extra.keys().map(|a| (*a, local())).collect(),
                empty: local(),
            },
            git_problem,
            path,
        }
    }
}

async fn find(agent: Agent, settings: &Settings, path: &OsStr) -> Tool {
    let program = match &settings.agents[agent].program {
        Some(program) => program.is_file().then(|| program.clone()),
        // `which` también encuentra los `.cmd` que instala npm en Windows.
        None => which::which_in(agent.program(), Some(path), ".").ok(),
    };
    let Some(program) = program else { return Tool::default() };
    let found = Tool { state: ToolState::Unchecked, program: Some(program.clone()), ..Tool::default() };
    // De las que el usuario no usa basta con saber que están: no se les pregunta nada.
    if !settings.team.contains(&agent) {
        return found;
    }

    let status_args: Option<&[&str]> = match agent {
        Agent::Claude => Some(&["auth", "status", "--json"]),
        Agent::Gpt => Some(&["login", "status"]),
        Agent::Gemini | Agent::Grok => Some(&["models"]),
        Agent::Kimi => Some(&["provider", "list"]),
        // No tiene cómo preguntárselo. Lo dice al pedirle sus modelos: ver [`crate::models`].
        Agent::Mistral | Agent::Local1 | Agent::Local2 | Agent::Local(_) => None,
    };
    let status = async { Some(ask(&program, status_args?, path).await.unwrap_or_default()) };
    let sandbox = async {
        let needed = agent == Agent::Gpt && cfg!(target_os = "linux");
        if needed { ask(&program, &["sandbox", "--", "true"], path).await } else { None }
    };
    let (version, status, sandbox) = tokio::join!(ask(&program, &["--version"], path), status, sandbox);
    let version = version.and_then(|text| version_in(&text));
    let Some(status) = status else { return Tool { version, ..found } };
    // Ante la duda se da por buena: si no lo está, el propio programa lo dirá al usarlo.
    let state = if logged_out(&status) { ToolState::LoggedOut } else { ToolState::Ready };
    let sandbox_blocked = sandbox.is_some_and(|text| sandbox_blocked(&text));
    Tool { state, version, api_key: uses_api_key(agent, &status), sandbox_blocked, ..found }
}

/// "2.1.355 (Claude Code)", "codex-cli 0.179.0", "grok 2.0.25 (d45bc0d81417) [unified]"…
fn version_in(text: &str) -> Option<String> {
    text.split_whitespace().find(|word| word.starts_with(|c: char| c.is_ascii_digit())).map(Into::into)
}

fn logged_out(status: &str) -> bool {
    let words = [
        "\"loggedIn\": false",
        "Not logged in",
        "Please sign in",
        "You are not authenticated",
        "No providers configured",
    ];
    words.iter().any(|words| status.contains(words))
}

/// Es lo normal en Ubuntu 24.04. Se queja `bwrap`, que es con lo que Codex crea la zona.
fn sandbox_blocked(text: &str) -> bool {
    text.lines().any(|line| line.starts_with("bwrap: "))
}

fn uses_api_key(agent: Agent, status: &str) -> bool {
    let words = ["\"authMethod\": \"api_key\"", "API key", "XAI_API_KEY"];
    let listed = |word: &str| status.contains(word);
    // La cuenta de Kimi sale en su lista con este nombre; lo demás que haya va con clave.
    let kimi = agent == Agent::Kimi && listed("type=") && !listed("managed:kimi-code");
    kimi || words.iter().any(|word| listed(word))
}

/// Ejecuta una consulta rápida y devuelve todo lo que escribió.
async fn ask(program: &PathBuf, args: &[&str], path: &OsStr) -> Option<String> {
    let mut command = tokio::process::Command::new(program);
    command.args(args).env("PATH", path).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(crate::CREATE_NO_WINDOW);
    let output = tokio::time::timeout(Duration::from_secs(15), command.output()).await.ok()?.ok()?;
    let text = [output.stdout, output.stderr].concat();
    Some(String::from_utf8_lossy(&text).into_owned())
}

/// Dónde está git. Mientras no esté se vuelve a buscar: puede que lo estén instalando.
pub(crate) fn git() -> PathBuf {
    static FOUND: OnceLock<PathBuf> = OnceLock::new();
    let find = || which::which_in("git", Some(known_path(None)), ".").ok();
    match FOUND.get().cloned().or_else(find) {
        Some(program) => FOUND.get_or_init(|| program).clone(),
        None => "git".into(),
    }
}

/// El PATH con el que trabaja el usuario en su terminal.
async fn user_path() -> OsString {
    #[cfg(unix)]
    return known_path(shell_path().await);
    #[cfg(windows)]
    known_path(None)
}

/// El PATH de la terminal si se conoce, el nuestro y las carpetas de siempre.
fn known_path(shell: Option<OsString>) -> OsString {
    // El nuestro es el de cuando se abrió Unified; lo instalado después solo está en el registro.
    #[cfg(windows)]
    let newer = crate::windows::current_path();
    #[cfg(unix)]
    let newer: [OsString; 0] = [];
    let paths = shell.into_iter().chain(std::env::var_os("PATH")).chain(newer);
    let mut dirs: Vec<PathBuf> =
        paths.flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>()).collect();
    if cfg!(unix) {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    let mut add = |base: Option<PathBuf>, places: &[&str]| {
        let Some(base) = base else { return };
        // `components` pone las barras de cada sistema: en Windows, `.local\bin`.
        dirs.extend(places.iter().map(|place| base.join(place).components().collect::<PathBuf>()));
    };
    let home = [".local/bin", ".npm-global/bin", ".bun/bin", ".volta/bin", ".grok/bin", ".kimi-code/bin"];
    add(dirs::home_dir(), &home);
    if cfg!(windows) {
        add(dirs::data_local_dir(), &["Programs/OpenAI/Codex/bin", "agy/bin"]);
        add(dirs::config_dir(), &["npm"]);
        add(std::env::var_os("ProgramFiles").map(Into::into), &["Git/cmd"]);
    }
    let mut seen = HashSet::new();
    dirs.retain(|dir| !dir.as_os_str().is_empty() && seen.insert(dir.clone()));
    std::env::join_paths(dirs).unwrap_or_default()
}

/// Una app abierta desde el escritorio no hereda lo que el usuario añade en su `.zshrc` o
/// `.bashrc`, que es justo donde suelen estar `claude`, `codex` y `node`.
#[cfg(unix)]
async fn shell_path() -> Option<OsString> {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() {
        return None; // Abierta desde una terminal: ya tenemos su PATH.
    }
    let shell = std::env::var_os("SHELL")?;
    let mut command = tokio::process::Command::new(shell);
    command.args(["-ilc", r#"printf '\n<<%s>>\n' "$PATH""#]).stdin(Stdio::null()).kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(4), command.output()).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let path = text.rsplit_once("<<")?.1.split_once(">>")?.0;
    Some(path.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Respuestas reales de cada programa.
    #[test]
    fn sabe_quien_tiene_la_sesion_iniciada() {
        for (text, version) in [
            ("2.1.355 (Claude Code)", "2.1.355"),
            ("codex-cli 0.179.0\n", "0.179.0"),
            ("grok 1.0.118 (679acdc20aa7)", "1.0.118"),
            ("grok 2.0.25 (d45bc0d81417, public 1.0.116) [unified]", "2.0.25"),
            ("vibe-acp 3.2.7", "3.2.7"),
        ] {
            assert_eq!(version_in(text).as_deref(), Some(version));
        }
        for text in [
            "{\n  \"loggedIn\": false,\n  \"authMethod\": \"none\"\n}",
            "Not logged in",
            "Error: Please sign in to view available models. Launch the CLI without arguments to sign in.",
            "You are not authenticated.\n\nDefault model: grok-4.6",
            "(node:9764) ExperimentalWarning: SQLite is an experimental feature\nNo providers configured.",
        ] {
            assert!(logged_out(text), "{text}");
        }
        for (agent, text, api_key) in [
            (Agent::Claude, "{ \"loggedIn\": true, \"authMethod\": \"claude.ai\" }", false),
            (Agent::Claude, "{ \"loggedIn\": true, \"authMethod\": \"api_key\" }", true),
            (Agent::Gpt, "Logged in using ChatGPT", false),
            (Agent::Gpt, "Logged in using an API key - sk-…", true),
            (Agent::Grok, "You are logged in with grok.com.\nDefault model: grok-4.6", false),
            (Agent::Grok, "You are authenticated via XAI_API_KEY (environment variable).", true),
            (Agent::Kimi, "managed:kimi-code  type=kimi  models=3\nmio  type=openai  models=2", false),
            (Agent::Kimi, "mio  type=openai  models=2  source=inline", true),
            (Agent::Kimi, "", false),
        ] {
            assert!(!logged_out(text), "{text}");
            assert_eq!(uses_api_key(agent, text), api_key, "{text}");
        }
    }

    /// La primera, en un Ubuntu 24.04 recién instalado. Donde sí puede, no dice nada.
    #[test]
    fn sabe_cuando_linux_no_deja_trabajar_a_gpt() {
        assert!(sandbox_blocked("bwrap: loopback: Failed RTM_NEWADDR: Operation not permitted\n"));
        assert!(sandbox_blocked("bwrap: No permissions to create new namespace, likely because…"));
        assert!(!sandbox_blocked(""));
        assert!(!sandbox_blocked("error: unrecognized subcommand 'sandbox'"));
    }
}
