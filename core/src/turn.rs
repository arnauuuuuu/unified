//! Lo que va contando durante una respuesta una IA de las que se manejan por ACP (ver [`crate::acp`]).
//!
//! El protocolo es el mismo para todas, pero cada programa lo rellena a su manera: aquí se junta
//! todo en [`Update`]. Las pruebas de abajo son mensajes de verdad de cada uno.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use serde_json::{Map, Value};

use crate::{
    agent::{
        Action, ActionKind, ActionState, Failure, FailureKind, Update, classify, find_json, relative, tail,
    },
    gate::{LOOKING, OUTSIDE, command, files},
};

#[derive(Default)]
pub struct Turn {
    cwd: PathBuf,
    /// La respuesta tiene que ser un JSON, que es para el programa y no para leerlo.
    structured: bool,
    calls: HashMap<String, Call>,
    /// Lo que no se le ha dejado hacer.
    refused: HashSet<String>,
    /// El mensaje que está escribiendo, que llega a trozos, y su número si lo tiene.
    text: String,
    preview_at: Option<std::time::Instant>,
    number: Option<String>,
    /// El último mensaje entero.
    pub last: String,
    /// Se le ha dicho que no a algo y desde entonces no ha dicho ni hecho nada más.
    pub cut: bool,
    /// Un fallo que ha contado como si fuera un mensaje.
    pub failure: Option<Failure>,
}

/// Algo que hace la IA. Va llegando a trozos: cada uno trae solo lo que cambia.
#[derive(Default)]
struct Call {
    data: Map<String, Value>,
    shown: Option<Action>,
}

impl Turn {
    pub fn new(cwd: PathBuf, structured: bool) -> Self {
        Self { cwd, structured, ..Self::default() }
    }

    /// Una novedad de la conversación.
    pub fn update(&mut self, update: &Value) -> Vec<Update> {
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => {
                let Some(text) = update["content"]["text"].as_str() else { return vec![] };
                let number = update["messageId"].as_str().map(str::to_owned);
                let before = if number == self.number { None } else { self.flush() };
                (self.number, self.cut) = (number, self.cut && text.trim().is_empty());
                self.text += text;
                before.into_iter().collect()
            }
            Some("tool_call" | "tool_call_update") => {
                let Some(id) = update["toolCallId"].as_str() else { return vec![] };
                let new = !self.calls.contains_key(id);
                self.learn(id, update);
                if new {
                    self.cut = false;
                }
                let action = self.action(id, update);
                // Lo que estuviera escribiendo va antes que lo que hace.
                let before = if new { self.flush() } else { None };
                before.into_iter().chain(action.map(Update::Action)).collect()
            }
            // Kimi avisa así de que vuelve a intentarlo.
            Some("notice") => {
                let title = update["title"].as_str().unwrap_or_default();
                let attempt = title.rsplit_once("retrying (attempt ").and_then(|(_, n)| n.strip_suffix(')'));
                let reason = update["description"].as_str().unwrap_or_default();
                attempt.map(|attempt| retrying(attempt, reason)).into_iter().collect()
            }
            // Y así, Grok.
            Some("retry_state") if update["type"] == "retrying" => {
                let attempt = format!("{} de {}", update["attempt"], update["max_retries"]);
                vec![retrying(&attempt, update["reason"].as_str().unwrap_or_default())]
            }
            _ => vec![],
        }
    }

    /// Apunta algo que hace una IA, aunque no se enseñe: puede que luego pida permiso para hacerlo.
    pub fn learn(&mut self, id: &str, update: &Value) {
        let call = self.calls.entry(id.to_owned()).or_default();
        for (key, value) in update.as_object().into_iter().flatten().filter(|(_, value)| !value.is_null()) {
            call.data.insert(key.clone(), value.clone());
        }
        // Kimi, mientras lo piensa, manda los detalles como texto: un JSON a medio escribir.
        if !call.data.contains_key("rawInput")
            && let Some(input) = texts(update).first().and_then(|text| serde_json::from_str(text).ok())
            && matches!(input, Value::Object(_))
        {
            call.data.insert("rawInput".into(), input);
        }
    }

    /// Lo que quiere hacer al pedir permiso, con lo que ya había contado de ello.
    pub fn asked(&self, request: &Value) -> Value {
        let known = request["toolCallId"].as_str().and_then(|id| self.calls.get(id));
        let mut call = known.map(|call| call.data.clone()).unwrap_or_default();
        for key in ["kind", "rawInput", "locations", "_meta"] {
            if !request[key].is_null() {
                call.insert(key.into(), request[key].clone());
            }
        }
        Value::Object(call)
    }

    /// Si es algo que cambia archivos, según lo que ha contado.
    pub fn edits(&self, id: &str) -> bool {
        self.calls
            .get(id)
            .is_some_and(|call| matches!(kind(&call.data), Some("edit" | "write" | "delete" | "move")))
    }

    /// Si está esperando a que acabe algo que ha puesto en marcha.
    pub fn waiting(&self) -> bool {
        let running = |action: &Action| action.state == ActionState::Running;
        self.calls.values().any(|call| call.shown.as_ref().is_some_and(running))
    }

    pub fn refuse(&mut self, id: &str) {
        self.refused.insert(id.to_owned());
        self.cut = true;
    }

    /// Una vista parcial por cada 100 ms como máximo, sin enseñar planes internos.
    pub fn preview(&mut self) -> Option<Update> {
        if self.structured
            || self.text.trim().is_empty()
            || self.text.contains("agent executor error:")
            || self.preview_at.is_some_and(|at| at.elapsed().as_millis() < 100)
        {
            return None;
        }
        self.preview_at = Some(std::time::Instant::now());
        Some(Update::Preview(self.text.clone()))
    }

    /// El mensaje que tuviera a medias, que ya no va a seguir.
    pub fn flush(&mut self) -> Option<Update> {
        let text = std::mem::take(&mut self.text).trim().to_owned();
        self.number = None;
        self.preview_at = None;
        if text.is_empty() {
            return None;
        }
        // Los fallos de Gemini llegan como un mensaje más.
        if let Some((_, error)) = text.split_once("agent executor error:") {
            let start = error.split_once("Message: ").map_or(error, |(_, message)| message);
            let message = start.split_once(", Status:").map_or(start, |(message, _)| message).trim();
            let logged_out = error.contains("UNAUTHENTICATED").then_some(FailureKind::LoggedOut);
            let kind = logged_out.or_else(|| classify(error)).unwrap_or(FailureKind::Other);
            self.failure = Some(Failure::new(kind, message));
            return None;
        }
        let is_answer = self.structured && find_json(&text).is_some();
        self.last = text.clone();
        (!is_answer).then_some(Update::Message(text))
    }

    /// Qué enseñar de algo que hace, si ha cambiado desde la última vez.
    fn action(&mut self, id: &str, update: &Value) -> Option<Action> {
        let call = &self.calls[id];
        let status = call.data.get("status").and_then(Value::as_str);
        let ended = matches!(status, Some("completed" | "failed"));
        // Todavía no ha dicho qué es.
        if !ended && !call.data.contains_key("rawInput") {
            return None;
        }
        let (kind, label) = self.describe(&call.data)?;
        let refused = self.refused.contains(id);
        let output = if ended { output(update) } else { String::new() };
        // Lo que ha parado la revisión de cada programa, o Unified al escribir por Kimi.
        let blocked = |text: &str| {
            let whys = ["Auto mode blocked", "Smart approve blocked", "Hook denied", OUTSIDE, LOOKING];
            whys.iter().any(|why| text.contains(why))
        };
        let state = match status {
            Some("completed") if update["rawOutput"]["exit_code"].as_i64().unwrap_or(0) == 0 => {
                ActionState::Done
            }
            Some("failed") if refused || blocked(&output) => ActionState::Blocked,
            Some("completed" | "failed") => ActionState::Failed,
            _ => ActionState::Running,
        };
        // Cuando dice que no Unified, ellas cuentan que ha sido el usuario.
        let output = (!refused && !output.trim().is_empty()).then(|| tail(&output, 4000));
        let action = Action { key: id.to_owned(), kind, label, output, state };
        let call = self.calls.get_mut(id)?;
        (call.shown.as_ref() != Some(&action)).then(|| call.shown.insert(action).clone())
    }

    /// Qué está haciendo, en una línea. `None` si no le interesa al usuario.
    fn describe(&self, data: &Map<String, Value>) -> Option<(ActionKind, String)> {
        let call = Value::Object(data.clone());
        let input = &call["rawInput"];
        let title = call["title"].as_str().unwrap_or_default();
        let text = |key: &str| input[key].as_str().map(str::to_owned);
        let mut paths: Vec<_> = files(&call).iter().map(|file| relative(file, &self.cwd)).collect();
        paths.dedup();
        let path = paths.first().map(|path| if path.is_empty() { ".".to_owned() } else { path.clone() });

        let tool = tool(data).unwrap_or(title);
        if matches!(tool, "todo_write" | "TodoList" | "vibe.todo" | "update_steps") {
            return None; // Su lista de tareas.
        }
        if matches!(tool, "spawn_subagent" | "Agent" | "AgentSwarm" | "invoke_subagent" | "task") {
            let task = ["description", "Description", "Role", "Prompt"].iter().find_map(|key| text(key));
            return Some((ActionKind::Other, format!("Ayudante: {}", task.unwrap_or_default())));
        }
        Some(match kind(data) {
            Some("execute") => (ActionKind::Command, command(input).unwrap_or(title).to_owned()),
            Some("edit" | "write" | "delete" | "move") => {
                paths.truncate(5);
                (ActionKind::Edit, if paths.is_empty() { title.to_owned() } else { paths.join(", ") })
            }
            Some("think" | "switch_mode" | "plan" | "enter_plan" | "ask_user") => return None,
            _ => {
                if let Some(code) = text("code") {
                    (ActionKind::Command, code)
                } else if let Some(pattern) = text("pattern") {
                    (ActionKind::Search, pattern)
                } else if let Some(query) = text("query").or_else(|| text("url")) {
                    (ActionKind::Web, query)
                } else if let Some(path) = path {
                    (ActionKind::Read, path)
                } else if title.is_empty() {
                    return None; // Ha acabado sin llegar a decir qué era.
                } else {
                    (ActionKind::Other, title.to_owned())
                }
            }
        })
    }
}

/// El nombre de la herramienta, cuando el programa lo dice aparte del título.
fn tool(data: &Map<String, Value>) -> Option<&str> {
    let meta = data.get("_meta");
    let named =
        meta.and_then(|meta| meta["x.ai/tool"]["name"].as_str().or_else(|| meta["tool_name"].as_str()));
    named.or_else(|| data.get("name")?.as_str())
}

/// Grok al principio solo lo dice en sus datos aparte.
fn kind(data: &Map<String, Value>) -> Option<&str> {
    let own = || data.get("_meta")?["x.ai/tool"]["kind"].as_str();
    data.get("kind").and_then(Value::as_str).or_else(own)
}

fn texts(update: &Value) -> Vec<&str> {
    let parts = update["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    parts.iter().filter_map(|part| part["content"]["text"].as_str()).collect()
}

/// El resultado de algo que ha hecho, sin lo que le añade cada programa.
fn output(update: &Value) -> String {
    let raw = &update["rawOutput"];
    let streams: String = ["stdout", "stderr"].iter().filter_map(|key| raw[key].as_str()).collect();
    let found = [raw["output"].as_str().unwrap_or_default().to_owned(), streams, texts(update).join("\n")];
    let found = found.into_iter().find(|text| !text.trim().is_empty());
    let text = found.unwrap_or_else(|| raw.as_str().unwrap_or_default().to_owned());
    let text = plain(&text.replace("\r\n", "\n"));
    if text == "Command executed successfully." || text.ends_with("\n\nNo output from the command.") {
        return String::new();
    }
    match text.split_once("Command output:\n") {
        Some((start, output)) if start.starts_with("Command exited with code") => output.to_owned(),
        _ => text,
    }
}

/// Quita los colores de una consola: Grok los pide siempre.
fn plain(text: &str) -> String {
    let mut parts = text.split("\u{1b}[");
    let first = parts.next().unwrap_or_default().to_owned();
    // Cada código acaba en su primera letra.
    parts.fold(first, |text, part| {
        let end = part.find(|c: char| c.is_ascii_alphabetic()).map_or(part.len(), |end| end + 1);
        text + &part[end..]
    })
}

fn retrying(attempt: &str, reason: &str) -> Update {
    let has = |words: &[&str]| words.iter().any(|word| reason.to_lowercase().contains(word));
    let reason = if has(&["rate_limit", "rate limit", "429"]) {
        "demasiadas peticiones seguidas"
    } else if has(&["overloaded", "503", "529"]) {
        "el servicio está saturado"
    } else {
        "el servicio no responde"
    };
    Update::Retrying(format!("Reintentando ({attempt}): {reason}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que se enseña de una respuesta. `lines`: mensajes reales, sin los campos que no se usan.
    fn feed(turn: &mut Turn, lines: &str) -> Vec<Update> {
        let lines = lines.lines().filter(|line| !line.trim().is_empty());
        let mut updates: Vec<_> =
            lines.flat_map(|line| turn.update(&serde_json::from_str(line).expect(line))).collect();
        updates.extend(turn.flush());
        updates
    }

    fn turn() -> Turn {
        Turn::new("/copia".into(), false)
    }

    /// Las acciones, en corto: qué es, qué pone, cómo va y qué ha salido.
    fn actions(updates: &[Update]) -> Vec<(ActionKind, &str, ActionState, Option<&str>)> {
        let actions = updates.iter().filter_map(|update| match update {
            Update::Action(a) => Some((a.kind, a.label.as_str(), a.state, a.output.as_deref())),
            _ => None,
        });
        actions.collect()
    }

    use ActionKind::{Command, Edit, Read, Search};
    use ActionState::{Blocked, Done, Failed, Running};

    /// Grok 1.0.118.
    #[test]
    fn anticipo_sin_duplicar_el_mensaje_final() {
        let mut turn = turn();
        let chunk = serde_json::json!({"sessionUpdate":"agent_message_chunk","content":{"text":"hola"}});
        turn.update(&chunk);
        assert_eq!(turn.preview(), Some(Update::Preview("hola".into())));
        turn.update(&chunk);
        assert_eq!(turn.flush(), Some(Update::Message("holahola".into())));
        assert_eq!(turn.preview(), None);
        turn.structured = true;
        turn.update(&chunk);
        assert_eq!(turn.preview(), None);
    }

    #[test]
    fn entiende_a_grok() {
        let mut turn = turn();
        let updates = feed(
            &mut turn,
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Voy a "}}
{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"probar."}}
{"sessionUpdate":"tool_call","toolCallId":"1","title":"run_terminal_command","rawInput":{"command":"echo hola; exit 3","description":"Prueba"},"_meta":{"x.ai/tool":{"name":"run_terminal_command","kind":"execute","read_only":false}}}
{"sessionUpdate":"tool_call_update","toolCallId":"1","kind":"execute","title":"Execute `echo hola; exit 3`","content":[{"type":"content","content":{"type":"text","text":"Prueba"}}],"locations":[],"rawInput":{"variant":"Bash","command":"echo hola; exit 3","description":"Prueba","is_background":false}}
{"sessionUpdate":"tool_call_update","toolCallId":"1","status":"in_progress","content":[{"type":"content","content":{"type":"text","text":"hola\n"}}],"rawOutput":{"type":"Bash","output":[104,111,108,97,10],"exit_code":0}}
{"sessionUpdate":"tool_call_update","toolCallId":"1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"hola\n"}}],"rawOutput":{"type":"Bash","output":[104,111,108,97,10],"exit_code":3}}
{"sessionUpdate":"tool_call","toolCallId":"2","title":"todo_write","rawInput":{"merge":false},"_meta":{"x.ai/tool":{"name":"todo_write","kind":"plan"}}}
{"sessionUpdate":"tool_call_update","toolCallId":"2","kind":"think","title":"Updating plan","rawInput":{"variant":"TodoWrite"}}
{"sessionUpdate":"plan","entries":[{"content":"Uno","priority":"medium","status":"pending"}]}
{"sessionUpdate":"tool_call","toolCallId":"3","title":"grep","rawInput":{"pattern":"Tienda"},"_meta":{"x.ai/tool":{"name":"grep","kind":"search"}}}
{"sessionUpdate":"tool_call_update","toolCallId":"3","status":"completed","content":[{"type":"content","content":{"type":"text","text":"found 1 matches"}}],"rawOutput":{"type":"GrepSearch","stdout":[60]}}
{"sessionUpdate":"tool_call","toolCallId":"4","title":"list_dir","rawInput":{"target_directory":"/copia"},"_meta":{"x.ai/tool":{"name":"list_dir","kind":"list"}}}
{"sessionUpdate":"tool_call","toolCallId":"5","title":"write","rawInput":{"file_path":"/copia/src/a.js","content":"x"},"_meta":{"x.ai/tool":{"name":"write","kind":"write"}}}
{"sessionUpdate":"tool_call_update","toolCallId":"5","status":"failed","content":[{"type":"content","content":{"type":"text","text":"Hook denied: no"}}]}
{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Listo."}}"#,
        );
        assert_eq!(updates[0], Update::Message("Voy a probar.".into()));
        assert_eq!(updates.last(), Some(&Update::Message("Listo.".into())));
        assert_eq!(turn.last, "Listo.");
        assert_eq!(
            actions(&updates),
            [
                (Command, "echo hola; exit 3", Running, None),
                (Command, "echo hola; exit 3", Failed, Some("hola")),
                (Search, "Tienda", Running, None),
                (Search, "Tienda", Done, Some("found 1 matches")),
                (Read, ".", Running, None),
                (Edit, "src/a.js", Running, None),
                (Edit, "src/a.js", Blocked, Some("Hook denied: no")),
            ]
        );
    }

    /// Grok 2.0.25.
    #[test]
    fn entiende_a_grok_2() {
        let updates = feed(
            &mut turn(),
            r#"{"sessionUpdate":"tool_call","toolCallId":"1","title":"Execute","rawInput":{"code":"await host.read('a.js')","background":false}}
{"sessionUpdate":"tool_call_update","toolCallId":"1","kind":"other","title":"Execute code","locations":[],"rawInput":{"code":"await host.read('a.js')","background":false}}
{"sessionUpdate":"tool_call_update","toolCallId":"1","kind":"other","status":"completed","title":"Execute code","content":[{"type":"content","content":{"type":"text","text":"Script completed"}}],"rawInput":{"code":"await host.read('a.js')","background":false}}
{"sessionUpdate":"tool_call","toolCallId":"2","title":"Delete","rawInput":{"path":"src/uno.js"},"_meta":{"x.ai/tool":{"version":1,"name":"Delete","kind":"delete","read_only":false}}}
{"sessionUpdate":"tool_call_update","toolCallId":"2","kind":"delete","title":"src/uno.js","locations":[{"path":"src/uno.js"}],"rawInput":{"path":"src/uno.js"}}
{"sessionUpdate":"tool_call","toolCallId":"3","title":"ask_user_question","rawInput":{"questions":[]},"_meta":{"x.ai/tool":{"version":1,"name":"ask_user_question","kind":"ask_user","read_only":true}}}
{"sessionUpdate":"tool_call_update","toolCallId":"4","kind":"other","status":"failed","content":[{"type":"content","content":{"type":"text","text":"No."}}]}"#,
        );
        let code = "await host.read('a.js')";
        assert_eq!(
            actions(&updates),
            [
                (Command, code, Running, None),
                (Command, code, Done, Some("Script completed")),
                (Edit, "src/uno.js", Running, None),
            ]
        );
    }

    /// Kimi 2.10.2.
    #[test]
    fn entiende_a_kimi() {
        let mut turn = turn();
        let updates = feed(
            &mut turn,
            r#"{"sessionUpdate":"tool_call","toolCallId":"1","title":"Bash","kind":"execute","status":"pending","content":[{"type":"content","content":{"type":"text","text":"{\"command\": \"touch"}}]}
{"sessionUpdate":"tool_call_update","toolCallId":"1","status":"in_progress","content":[{"type":"content","content":{"type":"text","text":"{\"command\": \"touch x.txt\"}"}}]}
{"sessionUpdate":"tool_call_update","toolCallId":"1","title":"Running: touch x.txt","kind":"execute","status":"in_progress","rawInput":{"command":"touch x.txt"},"content":[{"type":"content","content":{"type":"text","text":"{\"command\":\"touch x.txt\"}"}}]}"#,
        );
        assert_eq!(actions(&updates), [(Command, "touch x.txt", Running, None)]);

        // Pide permiso sin decir qué comando es de la misma forma que lo ha contado.
        let request = r#"{"toolCallId":"1","title":"Bash","content":[{"type":"content","content":{"type":"text","text":"touch x.txt"}}]}"#;
        let asked = turn.asked(&serde_json::from_str(request).unwrap());
        assert_eq!((command(&asked["rawInput"]), &asked["kind"]), (Some("touch x.txt"), &"execute".into()));
        turn.refuse("1");
        assert!(turn.cut);
        let updates = feed(
            &mut turn,
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"1","status":"failed","content":[{"type":"content","content":{"type":"text","text":"Tool \"Bash\" was not run because the user rejected the approval request."}}],"rawOutput":"Tool \"Bash\" was not run because the user rejected the approval request."}"#,
        );
        assert_eq!(actions(&updates), [(Command, "touch x.txt", Blocked, None)], "no ha sido el usuario");
        assert!(turn.cut, "eso no es seguir");

        let updates = feed(
            &mut turn,
            r#"{"sessionUpdate":"notice","severity":"warning","title":"Model request failed; retrying (attempt 2)","description":"in 1s · rate_limit · 429 · Too Many Requests"}
{"sessionUpdate":"tool_call","toolCallId":"2","title":"Bash","kind":"execute","status":"pending","content":[{"type":"content","content":{"type":"text","text":"{\"command\": \"true\"}"}}]}
{"sessionUpdate":"tool_call_update","toolCallId":"2","status":"completed","content":[{"type":"content","content":{"type":"text","text":"Command executed successfully."}}],"rawOutput":"Command executed successfully."}
{"sessionUpdate":"tool_call","toolCallId":"3","title":"Glob","kind":"read","status":"pending","content":[{"type":"content","content":{"type":"text","text":"{\"pattern\": \"*.md\"}"}}]}
{"sessionUpdate":"tool_call_update","toolCallId":"3","title":"Searching *.md","kind":"read","status":"in_progress","rawInput":{"pattern":"*.md"},"locations":[{"path":"/copia"}]}
{"sessionUpdate":"tool_call","toolCallId":"4","title":"TodoList","kind":"other","status":"in_progress","rawInput":{"todos":[]}}"#,
        );
        assert_eq!(updates[0], Update::Retrying("Reintentando (2): demasiadas peticiones seguidas.".into()));
        assert_eq!(
            actions(&updates),
            [
                (Command, "true", Running, None),
                (Command, "true", Done, None),
                (Search, "*.md", Running, None)
            ]
        );
        assert!(!turn.cut);
    }

    /// Mistral Vibe 3.2.7.
    #[test]
    fn entiende_a_mistral() {
        let updates = feed(
            &mut turn(),
            r#"{"toolCallId":"1","title":"bash: npm test","kind":"execute","status":"in_progress","rawInput":{"command":"npm test","description":"Prueba"},"_meta":{"tool_name":"bash","effect_kind":"shell"},"sessionUpdate":"tool_call"}
{"toolCallId":"1","kind":"execute","status":"in_progress","content":[{"content":{"text":"1 passed\n","type":"text"},"type":"content"}],"sessionUpdate":"tool_call_update"}
{"toolCallId":"1","kind":"execute","status":"completed","rawOutput":{"stdout":"1 passed\n","stderr":"","output":"","truncated":false},"sessionUpdate":"tool_call_update"}
{"content":{"text":"Uno.","type":"text"},"messageId":"a","sessionUpdate":"agent_message_chunk"}
{"content":{"text":"Dos.","type":"text"},"messageId":"b","sessionUpdate":"agent_message_chunk"}
{"toolCallId":"2","title":"Editing LEEME.md","kind":"edit","status":"in_progress","content":[{"path":"LEEME.md","oldText":"a","newText":"b","type":"diff"}],"locations":[{"path":"/copia/LEEME.md"}],"rawInput":{"filePath":"LEEME.md"},"_meta":{"tool_name":"edit"},"sessionUpdate":"tool_call"}
{"toolCallId":"2","kind":"edit","status":"failed","content":[{"content":{"text":"Smart approve blocked this action: no se ha pedido.","type":"text"},"type":"content"}],"sessionUpdate":"tool_call_update"}
{"toolCallId":"3","title":"Writing 1 todos","kind":"other","status":"in_progress","rawInput":{"action":"write"},"_meta":{"tool_name":"vibe.todo"},"sessionUpdate":"tool_call"}"#,
        );
        let blocked = Some("Smart approve blocked this action: no se ha pedido.");
        assert_eq!(
            actions(&updates),
            [
                (Command, "npm test", Running, None),
                (Command, "npm test", Done, Some("1 passed")),
                (Edit, "LEEME.md", Running, None),
                (Edit, "LEEME.md", Blocked, blocked),
            ]
        );
        assert_eq!(updates[2..4], [Update::Message("Uno.".into()), Update::Message("Dos.".into())]);
    }

    /// Antigravity 1.6.2.
    #[test]
    fn entiende_a_gemini() {
        let mut turn = turn();
        let updates = feed(
            &mut turn,
            r#"{"sessionUpdate":"tool_call","toolCallId":"1","name":"run_command","args":{"CommandLine":"npm test"},"status":"in_progress","kind":"execute","title":"npm test","rawInput":{"CommandLine":"npm test","toolSummary":"Prueba"}}
{"sessionUpdate":"tool_call_update","toolCallId":"1","name":"run_command","status":"pending","kind":"execute","title":"npm test","rawInput":{"CommandLine":"npm test","toolSummary":"Prueba"}}
{"sessionUpdate":"tool_call_update","toolCallId":"1","name":"run_command","status":"completed","kind":"execute","title":"npm test","rawInput":{"CommandLine":"npm test"},"rawOutput":{"output":"Command exited with code 3.\n\nCommand output:\nhola\r\n","exit_code":3},"content":[{"type":"content","content":{"type":"text","text":"Command exited with code 3.\n\nCommand output:\nhola\r\n"}}]}
{"sessionUpdate":"tool_call","toolCallId":"2","name":"run_command","status":"completed","kind":"execute","title":"true","rawInput":{"CommandLine":"true"},"rawOutput":{"output":"Command exited with code 0.\n\nNo output from the command.","exit_code":0}}
{"sessionUpdate":"tool_call","toolCallId":"3","name":"edit_file","status":"completed","kind":"edit","title":"File LEEME.md","locations":[{"path":"/copia/LEEME.md"}],"rawInput":{"Path":"/copia/LEEME.md"},"rawOutput":{},"content":[{"type":"diff","path":"/copia/LEEME.md","newText":"b"}]}
{"sessionUpdate":"tool_call","toolCallId":"4","name":"update_steps","status":"completed","kind":"other","title":"Run update_steps","rawInput":{"steps":[]}}"#,
        );
        assert_eq!(
            actions(&updates),
            [
                (Command, "npm test", Running, None),
                (Command, "npm test", Failed, Some("hola")),
                (Command, "true", Done, None),
                (Edit, "LEEME.md", Done, None),
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn en_windows_gemini_tambien_nombra_cada_archivo_una_vez() {
        let mut turn = Turn::new(r"C:\copia ñ".into(), false);
        let updates = feed(
            &mut turn,
            r#"{"sessionUpdate":"tool_call","toolCallId":"1","name":"edit_file","status":"completed","kind":"edit","title":"File a.md","locations":[{"path":"/C:/copia ñ/src/a.md"}],"rawInput":{"Path":"C:\\copia ñ\\src\\a.md"},"rawOutput":{}}"#,
        );
        assert_eq!(actions(&updates), [(Edit, "src/a.md", Done, None)]);
    }

    #[test]
    fn los_fallos_de_gemini_llegan_como_un_mensaje_mas() {
        for (error, kind, message) in [
            (
                "Error 401, Message: API key not valid., Status: UNAUTHENTICATED, Details: []",
                FailureKind::LoggedOut,
                "API key not valid.",
            ),
            (
                "Error 429, Message: You exceeded your current quota., Status: RESOURCE_EXHAUSTED, Details: []",
                FailureKind::UsageLimit,
                "You exceeded your current quota.",
            ),
        ] {
            let mut turn = turn();
            let text = format!("\n⚠ agent executor error: generating and executing: {error}\n");
            let update = serde_json::json!({
                "sessionUpdate": "agent_message_chunk", "messageId": "step-1",
                "content": { "type": "text", "text": text }
            });
            assert_eq!(turn.update(&update), []);
            assert_eq!(turn.flush(), None, "no se enseña como si lo hubiera dicho ella");
            assert_eq!(turn.failure, Some(Failure::new(kind, message)));
        }
    }

    #[test]
    fn quita_los_colores() {
        assert_eq!(plain("\u{1b}[1;33m2 fallos\u{1b}[39m\u{1b}[0K, ¡ay!"), "2 fallos, ¡ay!");
        assert_eq!(plain("[1] nada que quitar"), "[1] nada que quitar");
    }

    #[test]
    fn la_respuesta_en_json_no_se_ensena() {
        let mut turn = Turn::new("/copia".into(), true);
        let chunk = |text: &str| {
            let content = serde_json::json!({ "type": "text", "text": text });
            serde_json::json!({ "sessionUpdate": "agent_message_chunk", "content": content }).to_string()
        };
        assert_eq!(
            feed(&mut turn, &chunk("Miro el proyecto.")),
            [Update::Message("Miro el proyecto.".into())]
        );
        assert_eq!(feed(&mut turn, &chunk("```json\n{\"tasks\": []}\n```")), []);
        assert_eq!(find_json(&turn.last), Some(serde_json::json!({ "tasks": [] })));
    }
}
