//! Gemini, Grok, Kimi y Mistral, a través de ACP, que es como les hablan los editores.
//!
//! Formato: <https://agentclientprotocol.com>. El programa se queda abierto mientras responde: va
//! contando lo que hace (ver [`Turn`]) y pregunta lo que su propia revisión no tiene claro, que lo
//! contesta Unified (ver [`Gate`]).

use std::time::Duration;

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Split},
    process::ChildStdout,
    sync::mpsc::{UnboundedSender, unbounded_channel},
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};
use tokio_util::sync::CancellationToken;

use crate::{
    agent::{
        Access, Agent, Failure, FailureKind, Finished, Run, Update, classify, collect, explain, find_json,
        spawn,
    },
    gate::Gate,
    models::{Level, Model, Models, sorted, text},
    process::Process,
    turn::Turn,
};

/// Lo que puede pasar sin decir nada. Al responder al usuario, solo se avisa.
const PATIENCE: Duration = Duration::from_secs(120);

const KEEP_GOING: &str = "Eso aquí no está permitido. Sigue sin ello y, si hacía falta, dilo al acabar.";

/// Ejecuta `run` hasta el final o hasta que se cancele `stop`.
pub async fn run(
    run: &Run,
    stop: &CancellationToken,
    on: &mut (dyn FnMut(Update) + Send),
) -> Result<Finished, Failure> {
    let mut link = Link::open(run, stop, on)?;
    let result = link.answer().await;
    link.close(result).await
}

/// Le pregunta qué modelos tiene, sin mandarle ningún mensaje.
pub async fn models(run: &Run) -> Result<Models, Failure> {
    let (stop, mut on) = (CancellationToken::new(), |_| {});
    let mut link = Link::open(run, &stop, &mut on)?;
    let result = link.models().await;
    link.close(result).await
}

/// Los modos en los que puede trabajar cada una, del mejor al que se conforma. Grok no tiene: lo
/// suyo va al abrir la conversación.
fn modes(run: &Run) -> &'static [&'static str] {
    match (run.agent, run.access) {
        (Agent::Gemini, Access::Work) => &["auto", "accept-edits"],
        (Agent::Kimi, Access::Work) => &["yolo"],
        (Agent::Gemini | Agent::Kimi, Access::ReadOnly) => &["default"],
        (Agent::Mistral, Access::Work) => &["smart-approve", "accept-edits"],
        (Agent::Mistral, Access::ReadOnly) => &["ask"],
        _ => &[],
    }
}

/// Una conversación abierta con el programa.
struct Link<'a> {
    run: &'a Run,
    stop: &'a CancellationToken,
    on: &'a mut (dyn FnMut(Update) + Send),
    process: Process,
    /// Soltarlo le cierra la entrada, que es como se le dice que ya está.
    input: Option<UnboundedSender<String>>,
    lines: Split<BufReader<ChildStdout>>,
    errors: JoinHandle<String>,
    exited: bool,
    calls: u64,
    session: String,
    gate: Gate,
    turn: Turn,
}

/// Por qué no se ha podido seguir.
enum Halt {
    /// El programa se ha cerrado.
    Closed,
    /// Ha contestado con un error.
    Refused(Value),
    Failed(Failure),
}

impl From<Failure> for Halt {
    fn from(failure: Failure) -> Self {
        Halt::Failed(failure)
    }
}

impl<'a> Link<'a> {
    fn open(
        run: &'a Run,
        stop: &'a CancellationToken,
        on: &'a mut (dyn FnMut(Update) + Send),
    ) -> Result<Self, Failure> {
        let args: &[&str] = match run.agent {
            Agent::Grok => &["--no-auto-update", "agent", "stdio"],
            Agent::Mistral => &[],
            Agent::Gemini => &["acp", "--process-per-session"],
            _ => &["acp"],
        };
        let env = [
            ("KIMI_CODE_NO_AUTO_UPDATE", "1"),
            // Vibe solo ofrece su modo de revisión si se le pide al arrancar.
            ("VIBE_DEFAULT_APPROVAL_POLICY", modes(run).first().copied().unwrap_or_default()),
        ];
        let mut process = spawn(run, args, &env)?;
        let child = &mut process.child;

        // Escribe aparte: si el programa no leyera hasta que se le lea a él, nadie seguiría.
        let mut stdin = child.stdin.take().expect("stdin");
        let (input, mut messages) = unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(message) = messages.recv().await {
                if stdin.write_all(message.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
        });
        let lines = BufReader::new(child.stdout.take().expect("stdout")).split(b'\n');
        let errors = collect(child.stderr.take().expect("stderr"));
        Ok(Self {
            process,
            input: Some(input),
            lines,
            errors,
            exited: false,
            calls: 0,
            session: String::new(),
            gate: Gate { access: run.access, cwd: run.cwd.clone() },
            turn: Turn::new(run.cwd.clone(), run.schema.is_some()),
            run,
            stop,
            on,
        })
    }

    /// Cierra el programa, dándole un momento para que guarde la conversación.
    async fn close<T>(mut self, result: Result<T, Halt>) -> Result<T, Failure> {
        let stopped = self.stop.is_cancelled();
        if stopped {
            self.send(json!({ "method": "session/cancel", "params": { "sessionId": self.session } }));
        }
        self.input = None;
        let _ = timeout(Duration::from_secs(3), async { while self.read().await.is_some() {} }).await;
        // Con él se van los servidores que haya olvidado parar.
        if stopped {
            self.process.stop().await
        } else {
            drop(self.process)
        }
        match result {
            Ok(result) => Ok(result),
            Err(_) if stopped => Err(Failure::stopped()),
            Err(Halt::Closed) => Err(explain(self.run.agent, self.errors).await),
            Err(Halt::Refused(error)) => Err(failure(&error)),
            Err(Halt::Failed(failure)) => Err(failure),
        }
    }

    // --- La conversación -------------------------------------------------------------

    async fn answer(&mut self) -> Result<Finished, Halt> {
        let mut session = self.start().await?;
        let limited = self.set_mode(&session).await? || self.run.access == Access::ReadOnly;
        self.set_model(&mut session).await?;
        self.set_effort(&mut session).await?;

        let mut text = self.run.prompt.clone();
        if limited {
            text += "\n\nLos únicos comandos que puedes ejecutar son los que miran sin cambiar nada, como \
                     `git diff`, `git log`, `ls` o `grep`, y solo dentro de la carpeta en la que trabajas.";
        }
        if let Some(schema) = &self.run.schema {
            text +=
                &format!("\n\nResponde solo con un JSON que cumpla este esquema, sin nada más:\n{schema}");
        }
        let (mut refusals, mut insisted) = (0, false);
        loop {
            self.turn.cut = false;
            let message = json!([{ "type": "text", "text": text }]);
            let params = json!({ "sessionId": self.session, "prompt": message });
            let end = self.call("session/prompt", params).await?;
            self.settle().await;
            if let Some(failure) = self.turn.failure.take() {
                return Err(failure.into());
            }
            let why = match end["stopReason"].as_str() {
                // Un «no» les corta la respuesta a Gemini y a Grok, pero si se les dice algo siguen.
                Some("end_turn" | "cancelled") if self.turn.cut && refusals < 12 => {
                    refusals += 1;
                    text = KEEP_GOING.into();
                    continue;
                }
                Some("end_turn" | "cancelled") if self.turn.cut => {
                    "Se ha parado: pide una y otra vez cosas que aquí no se le permiten."
                }
                Some("end_turn") => {
                    let message = self.turn.last.clone();
                    let structured = self.run.schema.as_ref().and_then(|_| find_json(&message));
                    if self.run.schema.is_some() && structured.is_none() && !insisted {
                        insisted = true;
                        text = "Responde ahora solo con el JSON que se te ha pedido.".into();
                        continue;
                    }
                    return Ok(Finished { message, structured });
                }
                Some("max_tokens") => "Su respuesta era demasiado larga y se ha cortado.",
                Some("max_turn_requests") => {
                    "Ha llegado al máximo de pasos seguidos que le deja su programa."
                }
                Some("refusal") => "No ha querido responder a esto.",
                _ => "Su programa ha cortado la respuesta.",
            };
            return Err(Failure::new(FailureKind::Other, why).into());
        }
    }

    /// Entra y abre la conversación, nueva o la que había. Devuelve lo que ofrece para ella.
    async fn start(&mut self) -> Result<Value, Halt> {
        let (kimi, grok) = (self.run.agent == Agent::Kimi, self.run.agent == Agent::Grok);
        let mut hello = json!({
            "protocolVersion": 1,
            "clientInfo": { "name": "unified", "title": "Unified", "version": env!("CARGO_PKG_VERSION") },
            // Kimi no revisa lo que escribe, así que lo escribe a través de Unified.
            "clientCapabilities": { "fs": { "readTextFile": kimi, "writeTextFile": kimi }, "terminal": false },
        });
        if kimi {
            hello["clientCapabilities"]["session"] = json!({ "notices": {} });
        }
        let hello = self.call("initialize", hello).await?;

        let mut params = json!({ "cwd": self.run.cwd, "mcpServers": [] });
        if grok {
            let offered = hello["authMethods"].as_array().map(Vec::as_slice).unwrap_or_default();
            let has = |id: &&&str| offered.iter().any(|method| method["id"] == **id);
            // La sesión del usuario va antes que una clave, que se paga aparte.
            if let Some(method) = ["cached_token", "xai.api_key"].iter().find(has) {
                let method = json!({ "methodId": method, "_meta": { "headless": true } });
                self.call("authenticate", method).await?;
            } else if hello["_meta"]["defaultAuthMethodId"].is_null() {
                return Err(Failure::new(FailureKind::LoggedOut, "Grok no tiene la sesión iniciada.").into());
            }
            // Pregunta antes de cada cosa: ver [`Gate::veto`].
            let hooks = json!({ "PreToolUse": [{ "hookCallbackIds": ["unified"], "timeout": 20 }] });
            params["_meta"] = json!({ "x.ai/hooks": hooks });
            if self.run.access == Access::Work {
                params["_meta"]["autoMode"] = json!(true);
            }
        }

        if let Some(session) = &self.run.session {
            self.session = session.clone();
            params["sessionId"] = json!(session);
            return self.call("session/resume", params).await.map_err(|halt| match halt {
                Halt::Refused(error) if forgotten(&error) => {
                    Failure::new(FailureKind::Forgotten, failure(&error).message).into()
                }
                halt => halt,
            });
        }
        let session = self.call("session/new", params).await?;
        self.session = session["sessionId"].as_str().unwrap_or_default().to_owned();
        (self.on)(Update::Session(self.session.clone()));
        if let Some(own) = option(&session, MODEL).and_then(|option| text(&option["currentValue"])) {
            (self.on)(Update::Own(own, level(&session)));
        }
        Ok(session)
    }

    /// Los modelos que ofrece y el razonamiento de cada uno, que solo se sabe al ponerlo.
    async fn models(&mut self) -> Result<Models, Halt> {
        let mut session = self.start().await?;
        let Some(option) = option(&session, MODEL) else { return Ok(Models::default()) };
        let (id, own) = (option["id"].clone(), text(&option["currentValue"]));
        let model = |choice: &Value| {
            let id = text(&choice["value"])?;
            let name = text(&choice["name"]).unwrap_or_else(|| id.clone());
            Some(Model { id, name, ..Model::default() })
        };
        let mut models = Models { own: None, list: choices(option).filter_map(model).collect() };
        let own = own.map(|own| (own, level(&session)));
        for model in models.list.iter_mut().take(MANY) {
            if self.set(&mut session, &id, &json!(model.id)).await.is_ok() {
                (model.effort, model.efforts) = level(&session);
            }
        }
        if let Some((own, level)) = own {
            models.set_own(own, level);
        }
        // Que no salga entre las conversaciones del usuario, si su programa sabe borrarla.
        let _ = self.call("session/delete", json!({ "sessionId": self.session })).await;
        Ok(models)
    }

    /// Pone el mejor de sus modos que ofrezca. Devuelve si se ha tenido que conformar.
    async fn set_mode(&mut self, session: &Value) -> Result<bool, Halt> {
        let wanted = modes(self.run);
        let Some(best) = wanted.first() else { return Ok(false) };
        let name = self.run.agent.name();
        let offered = session["modes"]["availableModes"].as_array().map(Vec::as_slice).unwrap_or_default();
        let Some(mode) = wanted.iter().find(|mode| offered.iter().any(|one| one["id"] == **mode)) else {
            let why = format!("La versión de {name} que tienes no ofrece los modos que Unified necesita.");
            return Err(Failure::new(FailureKind::Outdated, why).into());
        };
        if session["modes"]["currentModeId"] != *mode {
            let params = json!({ "sessionId": self.session, "modeId": mode });
            self.call("session/set_mode", params).await?;
        }
        if mode != best && self.run.session.is_none() {
            (self.on)(Update::Notice(format!(
                "{name} no tiene aquí su modo automático: podrá editar archivos, pero no ejecutar comandos \
                 como los tests."
            )));
        }
        Ok(mode != best)
    }

    async fn set_model(&mut self, session: &mut Value) -> Result<(), Halt> {
        let Some(model) = &self.run.model else { return Ok(()) };
        let option = option(session, MODEL).unwrap_or(&Value::Null);
        let is = |value: &Value| value.as_str().is_some_and(|value| value.eq_ignore_ascii_case(model.trim()));
        let Some(choice) = choices(option).find(|choice| is(&choice["value"]) || is(&choice["name"])) else {
            let known: Vec<_> = choices(option).filter_map(|choice| choice["value"].as_str()).collect();
            let name = self.run.agent.name();
            let why = format!("{name} no tiene el modelo «{model}». Puedes poner: {}.", known.join(", "));
            return Err(Failure::new(FailureKind::Other, why).into());
        };
        let (id, value) = (option["id"].clone(), choice["value"].clone());
        self.set(session, &id, &value).await
    }

    /// Si el modelo no admite ese razonamiento, se queda con el suyo.
    async fn set_effort(&mut self, session: &mut Value) -> Result<(), Halt> {
        let Some(effort) = &self.run.effort else { return Ok(()) };
        let Some(option) = option(session, EFFORT) else { return Ok(()) };
        if !choices(option).any(|choice| choice["value"] == **effort) {
            return Ok(());
        }
        let id = option["id"].clone();
        self.set(session, &id, &json!(effort)).await
    }

    /// Cambia una opción de la conversación, y apunta en `session` cómo quedan todas: con cada
    /// modelo cambia el razonamiento que se puede elegir.
    async fn set(&mut self, session: &mut Value, id: &Value, value: &Value) -> Result<(), Halt> {
        let options = session["configOptions"].as_array().map(Vec::as_slice).unwrap_or_default();
        if options.iter().any(|option| option["id"] == *id && option["currentValue"] == *value) {
            return Ok(());
        }
        let params = json!({ "sessionId": self.session, "configId": id, "value": value });
        let mut after = self.call("session/set_config_option", params).await?;
        if after["configOptions"].is_array() {
            session["configOptions"] = after["configOptions"].take();
        }
        Ok(())
    }

    // --- Mensajes con el programa ----------------------------------------------------

    /// Le pide algo y espera la respuesta, atendiendo mientras a lo que cuente y pregunte.
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, Halt> {
        self.calls += 1;
        let id = self.calls;
        self.send(json!({ "id": id, "method": method, "params": params }));
        let stop = self.stop;
        loop {
            let mut message = tokio::select! {
                biased;
                _ = stop.cancelled() => return Err(Failure::stopped().into()),
                message = self.read() => message.ok_or(Halt::Closed)?,
                _ = sleep(PATIENCE) => {
                    if method != "session/prompt" {
                        let why = format!("`{}` no contesta.", self.run.agent.program());
                        return Err(Failure::new(FailureKind::Other, why).into());
                    }
                    // Gemini reintenta sin decirlo. Con un comando en marcha, en cambio, es normal.
                    if !self.turn.waiting() {
                        let text = "Lleva un rato sin decir nada: puede que su servicio esté saturado.";
                        (self.on)(Update::Retrying(text.into()));
                    }
                    continue;
                }
            };
            if message["method"].is_string() {
                self.attend(&message);
            } else if message["id"] == id {
                return match message.get_mut("error") {
                    Some(error) => Err(Halt::Refused(error.take())),
                    None => Ok(message["result"].take()),
                };
            }
        }
    }

    fn send(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        if let Some(input) = &self.input {
            let _ = input.send(format!("{message}\n"));
        }
    }

    /// Lo siguiente que diga, o `None` si se ha cerrado.
    async fn read(&mut self) -> Option<Value> {
        loop {
            // Una vez fuera, lo que quede por leer llega enseguida. Sin este límite, un proceso
            // que haya dejado abierto detrás nos tendría esperando.
            let patience = if self.exited { Duration::from_secs(1) } else { Duration::MAX };
            tokio::select! {
                biased;
                line = self.lines.next_segment() => {
                    let line = line.ok()??;
                    if let Ok(message) = serde_json::from_str(&String::from_utf8_lossy(&line)) {
                        return Some(message);
                    }
                }
                _ = self.process.child.wait(), if !self.exited => self.exited = true,
                _ = sleep(patience) => return None,
            }
        }
    }

    /// Lo último que dice puede llegar después de dar la respuesta por acabada.
    async fn settle(&mut self) {
        let end = Instant::now() + Duration::from_secs(2);
        let pause = Duration::from_millis(250);
        while Instant::now() < end
            && let Ok(Some(message)) = timeout(pause, self.read()).await
        {
            self.attend(&message);
        }
        self.turn.flush().into_iter().for_each(&mut *self.on);
    }

    /// Algo que cuenta o que pregunta el programa.
    fn attend(&mut self, message: &Value) {
        let params = &message["params"];
        let answer = match message["method"].as_str().unwrap_or_default() {
            "session/update" | "_x.ai/session_notification" => {
                let update = &params["update"];
                if params["sessionId"] == self.session.as_str() {
                    self.turn.update(update).into_iter().for_each(&mut *self.on);
                    if update["sessionUpdate"] == "agent_message_chunk"
                        && let Some(part) = self.turn.preview()
                    {
                        (self.on)(part);
                    }
                } else if let Some(id) = update["toolCallId"].as_str() {
                    self.turn.learn(id, update); // De un ayudante: no se enseña.
                }
                return;
            }
            "session/request_permission" => Ok(self.permission(params)),
            "_x.ai/hooks/run" => Ok(self.veto(params)),
            "fs/read_text_file" => self.gate.read(params),
            "fs/write_text_file" => self.gate.write(params),
            _ => Err(json!({ "code": -32601, "message": "Unified no tiene eso." })),
        };
        let Some(id) = message.get("id") else { return };
        self.send(match answer {
            Ok(result) => json!({ "id": id, "result": result }),
            Err(error) => json!({ "id": id, "error": error }),
        });
    }

    fn permission(&mut self, request: &Value) -> Value {
        let call = &request["toolCall"];
        let allowed = self.gate.allows(&self.turn.asked(call));
        if !allowed {
            self.turn.refuse(call["toolCallId"].as_str().unwrap_or_default());
        }
        // Solo por esta vez: cada cosa se mira por separado.
        let answer = if allowed { "allow_once" } else { "reject_once" };
        let mut options = request["options"].as_array().into_iter().flatten();
        match options.find(|option| option["kind"] == answer) {
            // Grok necesita que se le diga algo para no dejarlo ahí.
            Some(option) if !allowed && self.run.agent == Agent::Grok => json!({
                "outcome": { "outcome": "selected", "optionId": option["optionId"] },
                "_meta": { "followup_message": KEEP_GOING },
            }),
            Some(option) => json!({ "outcome": { "outcome": "selected", "optionId": option["optionId"] } }),
            None => json!({ "outcome": { "outcome": "cancelled" } }),
        }
    }

    fn veto(&mut self, request: &Value) -> Value {
        let id = request["toolUseId"].as_str().unwrap_or_default();
        match self.gate.veto(request, self.turn.edits(id)) {
            Some(why) => {
                self.turn.refuse(id);
                json!({ "decision": "deny", "systemMessage": why })
            }
            None => json!({ "decision": "continue" }),
        }
    }
}

/// Para qué es cada opción de una conversación.
const MODEL: &str = "model";
const EFFORT: &str = "thought_level";

/// A cuántos modelos se les pregunta el razonamiento. Quien use Kimi con otros proveedores puede
/// tener cientos.
const MANY: usize = 30;

fn option<'a>(session: &'a Value, category: &str) -> Option<&'a Value> {
    session["configOptions"].as_array()?.iter().find(|option| option["category"] == category)
}

/// Lo que se puede poner en una opción. A veces viene en grupos.
fn choices(option: &Value) -> impl Iterator<Item = &Value> {
    let options = option["options"].as_array().map(Vec::as_slice).unwrap_or_default();
    options.iter().flat_map(|choice| match choice["options"].as_array() {
        Some(group) => group.as_slice(),
        None => std::slice::from_ref(choice),
    })
}

/// El razonamiento que tiene puesto una conversación y los que admite.
fn level(session: &Value) -> Level {
    let Some(option) = option(session, EFFORT) else { return Level::default() };
    let efforts = choices(option).filter_map(|choice| text(&choice["value"]));
    (text(&option["currentValue"]), sorted(efforts.collect()))
}

/// Un error del programa, contado para el usuario.
fn failure(error: &Value) -> Failure {
    let (code, data) = (error["code"].as_i64().unwrap_or_default(), &error["data"]);
    // Cuando hay más detalle que el título («Internal error»), es lo que explica algo.
    let detail = data.as_str().or_else(|| data["message"].as_str()).or_else(|| data["detail"].as_str());
    let message = detail.or_else(|| error["message"].as_str()).unwrap_or("sin más detalles");
    let message = message.split("\n\n").next().unwrap_or(message); // Grok añade su configuración.
    // Kimi llama así también a quedarse sin uso.
    let message = message.strip_prefix("Authentication required: ").unwrap_or(message);
    let kind = match (code, classify(message)) {
        // Grok y Mistral tienen un número propio para eso.
        (-32003 | -31001, _) | (_, Some(FailureKind::UsageLimit)) => FailureKind::UsageLimit,
        (-32000, _) => FailureKind::LoggedOut,
        _ if data["http_status"] == 401 => FailureKind::LoggedOut,
        (_, kind) => kind.unwrap_or(FailureKind::Other),
    };
    Failure::new(kind, message)
}

/// Si el error es que ya no tiene la conversación que se quería retomar.
fn forgotten(error: &Value) -> bool {
    let text = error.to_string().to_lowercase();
    ["not found", "unknown session", "failed to read session"].iter().any(|words| text.contains(words))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Errores reales de cada programa.
    #[test]
    fn reconoce_los_errores_de_cada_uno() {
        let cases = [
            (
                r#"{"code":-32003,"message":"Rate limited","data":"API error (status 429 Too Many Requests): subscription:free-usage-exhausted: You have used all your free usage."}"#,
                FailureKind::UsageLimit,
                "You have used all your free usage.",
            ),
            (
                r#"{"code":-32603,"message":"Internal error","data":{"message":"Unauthorized (401) from https://api.x.ai/v1: Invalid Authentication\n\n  Model:     grok-4.6","http_status":401}}"#,
                FailureKind::LoggedOut,
                "Invalid Authentication",
            ),
            (
                r#"{"code":-32603,"message":"You've reached your weekly usage limit for your plan. It resets in 2 days.","data":{"code":"provider.api_error"}}"#,
                FailureKind::UsageLimit,
                "It resets in 2 days.",
            ),
            (
                r#"{"code":-31001,"message":"You're out of Vibe allowance.","data":{"reason":"usage_limit"}}"#,
                FailureKind::UsageLimit,
                "You're out of Vibe allowance.",
            ),
            (
                r#"{"code":-32000,"message":"Authentication required: You've reached your weekly usage limit for your plan."}"#,
                FailureKind::UsageLimit,
                "You've reached your weekly usage limit for your plan.",
            ),
            (r#"{"code":-32000,"message":"Authentication required"}"#, FailureKind::LoggedOut, "required"),
            (r#"{"code":-32603,"message":"Internal error"}"#, FailureKind::Other, "Internal error"),
        ];
        for (error, kind, end) in cases {
            let failure = failure(&serde_json::from_str(error).unwrap());
            assert_eq!(failure.kind, kind, "{error}");
            assert!(failure.message.ends_with(end), "{}", failure.message);
        }
    }

    #[test]
    fn distingue_una_conversacion_que_ya_no_esta() {
        for error in [
            r#"{"code":-32603,"message":"Failed to read session 0000; retry, or load it with session/load"}"#,
            r#"{"code":-32603,"message":"Path not found.","data":{"code":"FS_NOT_FOUND"}}"#,
            r#"{"code":-32602,"message":"Invalid params: Unknown sessionId: 0000"}"#,
            r#"{"code":-32602,"message":"Session not found: 0000"}"#,
        ] {
            assert!(forgotten(&serde_json::from_str(error).unwrap()), "{error}");
        }
        assert!(!forgotten(&json!({ "code": -32000, "message": "Authentication required" })));
    }
}
