//! GPT, a través de Codex (`codex exec`).
//!
//! Formato: <https://github.com/openai/codex/blob/main/codex-rs/exec/src/exec_events.rs>

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use serde_json::Value;

use crate::agent::{
    Access, Action, ActionKind, ActionState, Failure, FailureKind, Finished, Parser, Run, Update, classify,
    relative, tail,
};

pub fn args(run: &Run, schema: Option<&Path>) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["exec", "--json", "--color", "never"].map(Into::into).into();
    match run.access {
        Access::ReadOnly => args.extend(["--sandbox", "read-only"].map(Into::into)),
        // Escribe solo en su copia; si pide algo más, lo decide la revisión automática.
        Access::Work => args.push("--approve-for-me".into()),
    }
    #[cfg(windows)]
    if !chooses_sandbox(&user_config()) {
        args.extend(["--config", "windows.sandbox=unelevated"].map(Into::into));
    }
    args.extend(["--cd".into(), run.cwd.clone().into_os_string()]);
    if let Some(model) = &run.model {
        args.push(format!("--model={model}").into());
    }
    if let Some(effort) = &run.effort {
        args.extend(["--config".into(), format!("model_reasoning_effort={effort}").into()]);
    }
    if let Some(schema) = schema {
        args.extend(["--output-schema".into(), schema.into()]);
    }
    if let Some(session) = &run.session {
        args.extend(["resume".into(), session.into()]);
    }
    args.push("-".into());
    args
}

/// En Windows Codex no se protege solo: hay que elegir su «sandbox», cosa que propone al abrirlo
/// en una terminal. Sin él aprueba o rechaza cada orden una a una, y para revisar o repartir las
/// rechaza todas. Si el usuario no ha elegido, se usa el que no pide permisos de administrador.
#[cfg(any(windows, test))]
pub(crate) fn chooses_sandbox(config: &str) -> bool {
    let config: toml::Table = config.parse().unwrap_or_default();
    let get = |table: &str, key: &str| config.get(table)?.get(key);
    // La segunda es como se elegía antes, y sigue valiendo.
    get("windows", "sandbox").is_some()
        || get("features", "elevated_windows_sandbox").is_some_and(|on| on.as_bool() == Some(true))
}

/// La configuración del usuario para Codex. No tiene credenciales: van en otro archivo.
#[cfg(windows)]
pub(crate) fn user_config() -> String {
    let home = std::env::var_os("CODEX_HOME").map(PathBuf::from);
    let home = home.or_else(|| Some(dirs::home_dir()?.join(".codex")));
    home.and_then(|home| std::fs::read_to_string(home.join("config.toml")).ok()).unwrap_or_default()
}

pub struct Events {
    cwd: PathBuf,
    structured: bool,
    last_message: String,
    end: Option<Result<Finished, Failure>>,
}

impl Events {
    pub fn new(run: &Run) -> Self {
        Self {
            cwd: run.cwd.clone(),
            structured: run.schema.is_some(),
            last_message: String::new(),
            end: None,
        }
    }

    pub(crate) fn item(&mut self, item: &Value) -> Vec<Update> {
        let text = |key: &str| item[key].as_str().unwrap_or_default();
        let kind_and_label = match item["type"].as_str() {
            Some("agent_message") => {
                let message = text("text").trim();
                if message.is_empty() {
                    return vec![];
                }
                self.last_message = message.into();
                // La respuesta en JSON es para el programa, no para leerla.
                let is_answer = self.structured && message.starts_with('{');
                return if is_answer { vec![] } else { vec![Update::Message(message.into())] };
            }
            // Los de gravedad "warning" son avisos de configuración que no le sirven al usuario.
            Some("error") if item["severity"].is_null() => {
                return vec![Update::Notice(text("message").into())];
            }
            Some("command_execution") => (ActionKind::Command, unwrap_shell(text("command"))),
            Some("file_change") => {
                let changes = item["changes"].as_array().map(Vec::as_slice).unwrap_or_default();
                let paths = changes.iter().filter_map(|c| c["path"].as_str());
                let paths: Vec<_> = paths.map(|p| relative(p, &self.cwd)).collect();
                (ActionKind::Edit, paths.join(", "))
            }
            Some("web_search") => (ActionKind::Web, text("query").into()),
            Some("mcp_tool_call") => (ActionKind::Other, format!("{}: {}", text("server"), text("tool"))),
            Some("collab_tool_call") if text("tool") == "spawn_agent" => {
                (ActionKind::Other, "Ayudante".into())
            }
            _ => return vec![],
        };
        let (kind, label) = kind_and_label;
        let output = text("aggregated_output");
        let state = match text("status") {
            "in_progress" => ActionState::Running,
            "declined" => ActionState::Blocked,
            "failed" if output.contains("denied by sandbox") => ActionState::Blocked,
            "failed" => ActionState::Failed,
            _ => ActionState::Done,
        };
        vec![Update::Action(Action {
            key: text("id").into(),
            kind,
            label,
            output: (!output.trim().is_empty()).then(|| tail(output, 4000)),
            state,
        })]
    }
}

impl Parser for Events {
    fn line(&mut self, event: &Value) -> Result<Vec<Update>, Failure> {
        Ok(match event["type"].as_str() {
            Some("thread.started") => {
                event["thread_id"].as_str().map(|id| Update::Session(id.into())).into_iter().collect()
            }
            Some("item.started" | "item.updated" | "item.completed") => self.item(&event["item"]),
            // Los errores sueltos son reintentos; el definitivo llega en `turn.failed`.
            Some("error") => match retry(event["message"].as_str().unwrap_or_default()) {
                Some(count) => {
                    vec![Update::Retrying(format!("Reintentando ({count}): el servicio no responde."))]
                }
                None => vec![],
            },
            Some("turn.completed") => {
                let message = std::mem::take(&mut self.last_message);
                let structured = self.structured.then(|| serde_json::from_str(&message).ok()).flatten();
                self.end = Some(Ok(Finished { message, structured }));
                vec![]
            }
            Some("turn.failed") => {
                let message = event["error"]["message"].as_str().unwrap_or("Error desconocido");
                let kind = classify(message).unwrap_or(FailureKind::Other);
                self.end = Some(Err(Failure::new(kind, message)));
                vec![]
            }
            _ => vec![],
        })
    }

    fn end(&mut self) -> Option<Result<Finished, Failure>> {
        self.end.take()
    }
}

/// "Reconnecting... 2/5 (motivo)" → "2 de 5"
fn retry(message: &str) -> Option<String> {
    let count = message.strip_prefix("Reconnecting... ")?.split_whitespace().next()?;
    let (attempt, max) = count.split_once('/')?;
    Some(format!("{attempt} de {max}"))
}

/// Codex enseña `/bin/bash -lc 'npm test'` o `pwsh.exe -NoProfile -Command 'npm test'`; al
/// usuario le interesa `npm test`.
fn unwrap_shell(command: &str) -> String {
    let words = shlex::split(command).unwrap_or_default();
    if let [shell, flags @ .., script] = words.as_slice() {
        let name = shell.rsplit(['/', '\\']).next().unwrap_or(shell).to_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        let is_shell = name.ends_with("sh") || matches!(name, "powershell" | "cmd");
        if is_shell && !flags.is_empty() && flags.iter().all(|flag| flag.starts_with(['-', '/'])) {
            return script.clone();
        }
    }
    command.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quita_el_envoltorio_del_comando() {
        assert_eq!(unwrap_shell("/bin/bash -lc 'echo hola > a.txt && ls'"), "echo hola > a.txt && ls");
        assert_eq!(unwrap_shell("/bin/zsh -lc \"npm test\""), "npm test");
        let windows = r"'C:\Program Files\PowerShell\7\pwsh.exe' -NoProfile -Command 'npm test'";
        assert_eq!(unwrap_shell(windows), "npm test");
        assert_eq!(unwrap_shell(r"'C:\Windows\System32\cmd.exe' /c 'dir src'"), "dir src");
        assert_eq!(unwrap_shell("git status"), "git status");
        assert_eq!(unwrap_shell("bash instala.sh"), "bash instala.sh");
    }

    #[test]
    fn respeta_el_sandbox_que_haya_elegido_el_usuario() {
        assert!(chooses_sandbox("model = \"x\"\n[windows]\nsandbox = \"elevated\"\n"));
        assert!(chooses_sandbox("windows.sandbox = \"mxc\""));
        assert!(chooses_sandbox("[features]\nelevated_windows_sandbox = true"));
        assert!(!chooses_sandbox("[features]\nelevated_windows_sandbox = false"));
        assert!(!chooses_sandbox("[windows]\nsandbox_private_desktop = true"));
        assert!(!chooses_sandbox(""));
    }

    /// Eventos reales de Codex 0.179.0, sin los campos que no se usan.
    #[test]
    fn sigue_un_turno_completo() {
        let run = Run {
            agent: crate::agent::Agent::Gpt,
            program: "codex".into(),
            path: "".into(),
            cwd: "/copia".into(),
            prompt: String::new(),
            access: Access::Work,
            session: None,
            model: None,
            effort: None,
            schema: None,
        };
        let mut events = Events::new(&run);
        let lines = r#"{"type":"thread.started","thread_id":"01a2"}
{"type":"item.completed","item":{"id":"item_0","type":"error","message":"Model metadata not found","severity":"warning"}}
{"type":"turn.started"}
{"type":"item.started","item":{"id":"item_1","type":"file_change","changes":[{"path":"/copia/a.js","kind":"add"}],"status":"in_progress"}}
{"type":"item.completed","item":{"id":"item_2","type":"command_execution","command":"/bin/bash -lc 'touch /etc/x'","aggregated_output":"Command denied by sandbox","exit_code":1,"status":"failed"}}
{"type":"item.completed","item":{"id":"item_3","type":"agent_message","text":"Listo."}}
{"type":"turn.completed","usage":{"input_tokens":1500}}"#;
        let updates: Vec<_> = lines
            .lines()
            .flat_map(|line| events.line(&serde_json::from_str(line).unwrap()).unwrap())
            .collect();
        let action = |key: &str, kind, label: &str, output: Option<&str>, state| {
            let (key, label, output) = (key.into(), label.into(), output.map(Into::into));
            Update::Action(Action { key, kind, label, output, state })
        };
        let denied = Some("Command denied by sandbox");
        assert_eq!(
            updates,
            [
                Update::Session("01a2".into()),
                action("item_1", ActionKind::Edit, "a.js", None, ActionState::Running),
                action("item_2", ActionKind::Command, "touch /etc/x", denied, ActionState::Blocked),
                Update::Message("Listo.".into()),
            ]
        );
        assert_eq!(events.end(), Some(Ok(Finished { message: "Listo.".into(), structured: None })));
    }

    #[test]
    fn entiende_los_reintentos() {
        assert_eq!(retry("Reconnecting... 2/5 (unexpected status 401)").as_deref(), Some("2 de 5"));
        assert_eq!(retry("Otra cosa"), None);
    }
}
