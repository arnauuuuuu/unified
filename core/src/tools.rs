//! Qué programas hay instalados y si tienen la sesión iniciada.

use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};

use serde::Serialize;

use crate::{agent::Agent, settings::Settings};

#[derive(Debug, Clone, Default, Serialize)]
pub struct Tools {
    pub claude: Tool,
    pub gpt: Tool,
    /// Qué pasa con git, si pasa algo. Sin él no se pueden separar las copias.
    pub git_problem: Option<String>,
    /// PATH completo del usuario, no el recortado que reciben las apps de escritorio.
    #[serde(skip)]
    pub path: OsString,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Tool {
    pub state: ToolState,
    pub program: Option<PathBuf>,
    pub version: Option<String>,
    /// Va con una clave de API, que se paga por uso, y no con el plan del usuario.
    pub api_key: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    #[default]
    Missing,
    LoggedOut,
    Ready,
}

impl Tools {
    pub fn of(&self, agent: Agent) -> &Tool {
        match agent {
            Agent::Claude => &self.claude,
            Agent::Gpt => &self.gpt,
        }
    }

    pub async fn detect(settings: &Settings) -> Self {
        let path = user_path().await;
        let (claude, gpt) =
            tokio::join!(find(Agent::Claude, settings, &path), find(Agent::Gpt, settings, &path));
        let git_problem = crate::mirror::check_git().err().map(|e| e.to_string());
        Self { claude, gpt, git_problem, path }
    }
}

async fn find(agent: Agent, settings: &Settings, path: &OsStr) -> Tool {
    let program = match &settings.of(agent).program {
        Some(program) => program.is_file().then(|| program.clone()),
        // `which` también encuentra los `.cmd` que instala npm en Windows.
        None => which::which_in(agent.program(), Some(path), ".").ok(),
    };
    let Some(program) = program else { return Tool::default() };

    let status_args: &[&str] = match agent {
        Agent::Claude => &["auth", "status", "--json"],
        Agent::Gpt => &["login", "status"],
    };
    let (version, status) =
        tokio::join!(ask(&program, &["--version"], path), ask(&program, status_args, path));
    // "2.1.355 (Claude Code)" y "codex-cli 0.179.0"
    let version = version.and_then(|(_, text)| {
        text.split_whitespace().find(|word| word.starts_with(|c: char| c.is_ascii_digit())).map(Into::into)
    });
    // Ante la duda se da por buena: si no lo está, el propio programa lo dirá al usarlo.
    let (ok, status) = status.unwrap_or((true, String::new()));
    let says = |words: &[&str]| words.iter().any(|words| status.contains(words));
    let logged_out = !ok && says(&["\"loggedIn\": false", "Not logged in"]);
    let state = if logged_out { ToolState::LoggedOut } else { ToolState::Ready };
    let api_key = says(&["\"authMethod\": \"api_key\"", "API key"]);
    Tool { state, program: Some(program), version, api_key }
}

/// Ejecuta una consulta rápida y devuelve si fue bien y todo lo que escribió.
async fn ask(program: &PathBuf, args: &[&str], path: &OsStr) -> Option<(bool, String)> {
    let mut command = tokio::process::Command::new(program);
    command.args(args).env("PATH", path).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(crate::CREATE_NO_WINDOW);
    let output = tokio::time::timeout(Duration::from_secs(15), command.output()).await.ok()?.ok()?;
    let text = [output.stdout, output.stderr].concat();
    Some((output.status.success(), String::from_utf8_lossy(&text).into_owned()))
}

/// El PATH del proceso más el de la terminal del usuario y las carpetas de siempre.
///
/// Una app abierta desde el escritorio no hereda lo que el usuario añade en su
/// `.zshrc` o `.bashrc`, que es justo donde suelen estar `claude`, `codex` y `node`.
async fn user_path() -> OsString {
    let mut dirs: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    if cfg!(unix) {
        if let Some(path) = shell_path().await {
            dirs.extend(std::env::split_paths(&path));
        }
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    if let Some(home) = dirs::home_dir() {
        dirs.extend([".local/bin", ".npm-global/bin", ".bun/bin", ".volta/bin"].map(|d| home.join(d)));
    }
    let mut seen = HashSet::new();
    dirs.retain(|dir| !dir.as_os_str().is_empty() && seen.insert(dir.clone()));
    std::env::join_paths(dirs).unwrap_or_default()
}

async fn shell_path() -> Option<String> {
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
    Some(path.to_owned())
}
