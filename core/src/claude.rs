//! Claude, a través de Claude Code (`claude -p`).
//!
//! Formato: <https://code.claude.com/docs/en/headless>

use std::{ffi::OsString, path::PathBuf};

use serde_json::Value;

use crate::agent::{
    Access, Action, ActionKind, ActionState, Failure, FailureKind, Finished, Parser, Run, Update, classify,
    relative, tail,
};

/// `auto`: usar el modo automático, en el que Claude Code revisa cada acción antes de
/// hacerla. Sin él solo puede editar archivos, no ejecutar comandos como los tests.
pub fn args(run: &Run, auto: bool) -> Vec<OsString> {
    let mut args: Vec<OsString> =
        ["-p", "--output-format", "stream-json", "--verbose", "--permission-prompts", "none"]
            .map(Into::into)
            .into();
    if run.schema.is_none() {
        args.push("--include-partial-messages".into());
    }
    args.push("--permission-mode".into());
    match run.access {
        Access::ReadOnly => {
            args.extend(["dontAsk", "--disallowedTools", "Edit,Write,NotebookEdit"].map(Into::into))
        }
        Access::Work => args.push(if auto { "auto" } else { "acceptEdits" }.into()),
    }
    if let Some(model) = &run.model {
        args.push(format!("--model={model}").into());
    }
    if let Some(effort) = &run.effort {
        args.push(format!("--effort={effort}").into());
    }
    if let Some(schema) = &run.schema {
        args.extend(["--json-schema".into(), schema.to_string().into()]);
    }
    if let Some(session) = &run.session {
        args.extend(["--resume".into(), session.into()]);
    }
    args
}

/// Lo que Claude Code le dice al modelo si un comando no escribe nada: "(Bash completed…".
const NO_OUTPUT: &str = " completed with no output)";

pub struct Events {
    cwd: PathBuf,
    wants_auto: bool,
    preview: crate::live::Preview,
    structured: bool,
    /// Tipo de error que Claude Code ha puesto en su último mensaje, si lo hay.
    api_error: Option<String>,
    end: Option<Result<Finished, Failure>>,
}

impl Events {
    pub fn new(run: &Run, auto: bool) -> Self {
        Self {
            cwd: run.cwd.clone(),
            wants_auto: auto && run.access == Access::Work,
            preview: Default::default(),
            structured: run.schema.is_some(),
            api_error: None,
            end: None,
        }
    }

    fn system(&self, event: &Value) -> Result<Vec<Update>, Failure> {
        Ok(match event["subtype"].as_str() {
            Some("init") => {
                if self.wants_auto && event["permissionMode"] != "auto" {
                    return Err(Failure::new(
                        FailureKind::NoAutoMode,
                        "Tu cuenta o tu modelo no tiene el modo automático de Claude: podrá \
                         editar archivos, pero no ejecutar comandos como los tests.",
                    ));
                }
                event["session_id"].as_str().map(|id| Update::Session(id.into())).into_iter().collect()
            }
            Some("api_retry") => {
                let reason = match event["error"].as_str() {
                    Some("rate_limit") => "demasiadas peticiones seguidas",
                    Some("overloaded") => "el servicio está saturado",
                    Some("authentication_failed") => "no acepta tu sesión",
                    _ => "el servicio no responde",
                };
                vec![Update::Retrying(format!(
                    "Reintentando ({} de {}): {reason}.",
                    event["attempt"], event["max_retries"]
                ))]
            }
            Some("permission_denied") => {
                let Some(id) = event["tool_use_id"].as_str() else { return Ok(vec![]) };
                vec![Update::Action(Action {
                    key: id.into(),
                    kind: ActionKind::Other,
                    label: String::new(),
                    output: None,
                    state: ActionState::Blocked,
                })]
            }
            _ => vec![],
        })
    }

    fn assistant(&mut self, event: &Value) -> Vec<Update> {
        if let Some(error) = event["error"].as_str() {
            // El texto de este mensaje es el del error y vuelve a venir en el resultado.
            self.api_error = Some(error.into());
            return vec![];
        }
        let blocks = event["message"]["content"].as_array().map(Vec::as_slice).unwrap_or_default();
        blocks
            .iter()
            .filter_map(|block| match block["type"].as_str()? {
                "text" => {
                    let text = block["text"].as_str()?.trim();
                    (!text.is_empty()).then(|| Update::Message(text.into()))
                }
                "tool_use" => {
                    let (kind, label) = self.describe(block["name"].as_str()?, &block["input"])?;
                    Some(Update::Action(Action {
                        key: block["id"].as_str()?.into(),
                        kind,
                        label,
                        output: None,
                        state: ActionState::Running,
                    }))
                }
                _ => None,
            })
            .collect()
    }

    /// Resultados de las acciones: vuelven como mensajes "del usuario".
    fn tool_results(&self, event: &Value) -> Vec<Update> {
        let blocks = event["message"]["content"].as_array().map(Vec::as_slice).unwrap_or_default();
        blocks
            .iter()
            .filter(|block| block["type"] == "tool_result")
            .filter_map(|block| {
                let output = match &block["content"] {
                    Value::String(text) => text.clone(),
                    Value::Array(parts) => {
                        parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n")
                    }
                    _ => String::new(),
                };
                Some(Update::Action(Action {
                    key: block["tool_use_id"].as_str()?.into(),
                    kind: ActionKind::Other,
                    label: String::new(),
                    output: (!output.trim().is_empty() && !output.ends_with(NO_OUTPUT))
                        .then(|| tail(&output, 4000)),
                    state: if block["is_error"] == true { ActionState::Failed } else { ActionState::Done },
                }))
            })
            .collect()
    }

    fn result(&mut self, event: &Value) {
        let text = event["result"].as_str().unwrap_or_default().trim().to_owned();
        if event["is_error"] != true {
            let structured = event.get("structured_output").filter(|v| !v.is_null()).cloned();
            self.end = Some(Ok(Finished { message: text, structured }));
            return;
        }
        let message = if text.is_empty() || self.api_error.is_none() {
            let errors = event["errors"].as_array().map(Vec::as_slice).unwrap_or_default();
            let errors: Vec<_> = errors.iter().filter_map(Value::as_str).collect();
            if errors.is_empty() { text } else { errors.join("\n") }
        } else {
            text
        };
        let kind = match (self.api_error.as_deref(), event["api_error_status"].as_u64()) {
            (Some("rate_limit"), _) | (_, Some(429)) => FailureKind::UsageLimit,
            (Some("authentication_failed"), _) | (_, Some(401)) => FailureKind::LoggedOut,
            _ => classify(&message).unwrap_or(FailureKind::Other),
        };
        self.end = Some(Err(Failure::new(kind, message)));
    }

    /// Qué está haciendo, en una línea. `None` si no le interesa al usuario.
    fn describe(&self, tool: &str, input: &Value) -> Option<(ActionKind, String)> {
        let text = |key: &str| input[key].as_str().unwrap_or_default().to_owned();
        let path = |key: &str| relative(input[key].as_str().unwrap_or_default(), &self.cwd);
        Some(match tool {
            "Read" => (ActionKind::Read, path("file_path")),
            "Edit" | "MultiEdit" | "Write" => (ActionKind::Edit, path("file_path")),
            "NotebookEdit" => (ActionKind::Edit, path("notebook_path")),
            "Bash" | "PowerShell" | "Monitor" => (ActionKind::Command, text("command")),
            "Grep" | "Glob" => (ActionKind::Search, text("pattern")),
            "WebSearch" => (ActionKind::Web, text("query")),
            "WebFetch" => (ActionKind::Web, text("url")),
            "Task" | "Agent" => (ActionKind::Other, format!("Ayudante: {}", text("description"))),
            // Su organización interna: listas de tareas, búsqueda de herramientas…
            "TodoWrite" | "ToolSearch" | "StructuredOutput" => return None,
            _ if tool.starts_with("Task") => return None,
            _ => match tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
                Some((server, name)) => (ActionKind::Other, format!("{server}: {name}")),
                None => (ActionKind::Other, tool.to_owned()),
            },
        })
    }
}

impl Parser for Events {
    fn line(&mut self, event: &Value) -> Result<Vec<Update>, Failure> {
        // Lo que hacen sus ayudantes no se enseña: ya se ve que los ha lanzado.
        if event["parent_tool_use_id"].is_string() {
            return Ok(vec![]);
        }
        Ok(match event["type"].as_str() {
            Some("system") => self.system(event)?,
            Some("stream_event") if !self.structured => {
                let delta = &event["event"]["delta"];
                if delta["type"] == "text_delta"
                    && let Some(text) = delta["text"].as_str()
                {
                    return Ok(self.preview.append(text).into_iter().collect());
                }
                vec![]
            }
            Some("assistant") => {
                let updates = self.assistant(event);
                if updates.iter().any(|u| matches!(u, Update::Message(_))) {
                    self.preview = Default::default();
                }
                updates
            }
            Some("user") => self.tool_results(event),
            Some("result") => {
                self.result(event);
                vec![]
            }
            _ => vec![],
        })
    }

    fn end(&mut self) -> Option<Result<Finished, Failure>> {
        self.end.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Agent;

    fn events(access: Access) -> Events {
        let run = Run {
            agent: Agent::Claude,
            program: "claude".into(),
            path: "".into(),
            cwd: "/copia".into(),
            prompt: String::new(),
            access,
            session: None,
            model: None,
            effort: None,
            schema: None,
        };
        Events::new(&run, true)
    }

    /// Eventos reales de Claude Code 2.1.355, sin los campos que no se usan.
    fn feed(events: &mut Events, lines: &str) -> Vec<Update> {
        lines.lines().flat_map(|line| events.line(&serde_json::from_str(line).unwrap()).unwrap()).collect()
    }

    #[test]
    fn sigue_un_turno_completo() {
        let mut events = events(Access::Work);
        let updates = feed(
            &mut events,
            r#"{"type":"system","subtype":"init","session_id":"e0f1","permissionMode":"auto"}
{"type":"assistant","message":{"content":[{"type":"text","text":"Voy a crear el archivo."}]},"parent_tool_use_id":null}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Write","input":{"file_path":"/copia/src/a.js","content":"x"}}]}}
{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":"File created"}]}}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_2","name":"TodoWrite","input":{}}]}}
{"type":"assistant","message":{"content":[{"type":"text","text":"De un ayudante"}]},"parent_tool_use_id":"toolu_9"}
{"type":"result","subtype":"success","is_error":false,"result":"Listo."}"#,
        );
        let action = |label: &str, kind, state, output: Option<&str>| {
            let (key, label, output) = ("toolu_1".into(), label.into(), output.map(Into::into));
            Update::Action(Action { key, kind, label, output, state })
        };
        assert_eq!(
            updates,
            [
                Update::Session("e0f1".into()),
                Update::Message("Voy a crear el archivo.".into()),
                action("src/a.js", ActionKind::Edit, ActionState::Running, None),
                action("", ActionKind::Other, ActionState::Done, Some("File created")),
            ]
        );
        assert_eq!(events.end(), Some(Ok(Finished { message: "Listo.".into(), structured: None })));
    }

    #[test]
    fn distingue_quedarse_sin_uso_de_no_tener_sesion() {
        for (error, status, kind) in [
            ("rate_limit", 429, FailureKind::UsageLimit),
            ("authentication_failed", 401, FailureKind::LoggedOut),
        ] {
            let mut events = events(Access::Work);
            let lines = format!(
                r#"{{"type":"assistant","error":"{error}","message":{{"content":[{{"type":"text","text":"API Error"}}]}}}}
{{"type":"result","is_error":true,"api_error_status":{status},"result":"API Error"}}"#
            );
            assert_eq!(feed(&mut events, &lines), [], "el error no se repite como mensaje");
            assert_eq!(events.end(), Some(Err(Failure::new(kind, "API Error"))));
        }
    }

    #[test]
    fn avisa_si_la_cuenta_no_tiene_modo_automatico() {
        let init = serde_json::from_str(r#"{"type":"system","subtype":"init","permissionMode":"default"}"#);
        let init: Value = init.unwrap();
        assert_eq!(events(Access::Work).line(&init).unwrap_err().kind, FailureKind::NoAutoMode);
        assert!(events(Access::ReadOnly).line(&init).is_ok(), "para mirar no hace falta");
    }
}
