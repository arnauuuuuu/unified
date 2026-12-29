//! Con qué modelo y cuánto razonamiento trabaja cada IA, y qué otros puede usar.
//!
//! Lo dice su propio programa. No se le manda ningún mensaje, así que no gasta uso, y lo que se
//! prueba aquí no cambia lo que el usuario tenga puesto en él.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Split},
    process::{ChildStdin, ChildStdout},
    task::JoinHandle,
    time::timeout,
};

use crate::{
    acp,
    agent::{Agent, Each, Failure, FailureKind, Run, collect, explain, spawn},
    process::Process,
};

/// Hay programas que la primera vez tardan bastante en abrirse, sobre todo en Windows.
const PATIENCE: Duration = Duration::from_secs(60);

/// Los niveles de razonamiento, de menos a más: no todos los programas los dan en orden.
const SCALE: [&str; 11] =
    ["off", "none", "on", "minimal", "low", "medium", "high", "xhigh", "max", "ultra", "persistent"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Models {
    /// El que usa si no se elige otro en Unified. `None`: no se sabe.
    pub own: Option<Model>,
    /// Los que se pueden elegir.
    pub list: Vec<Model>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// Como lo llama su programa.
    pub id: String,
    pub name: String,
    /// El razonamiento que usa si no se elige otro. `None`: no se sabe o no tiene.
    pub effort: Option<String>,
    /// Los que admite. Vacío: no se puede elegir.
    pub efforts: Vec<String>,
}

/// Lo que se sabe de una, para no tener que preguntárselo cada vez que se abre Unified.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Known {
    /// La versión del programa que lo dijo.
    pub version: Option<String>,
    /// Cuándo, en milisegundos.
    pub at: u64,
    #[serde(flatten)]
    pub models: Models,
}

impl Default for Each<Option<Known>> {
    fn default() -> Self {
        Self::new(|_| None)
    }
}

impl Models {
    /// Qué modelo y qué razonamiento hay que pedirle para que trabaje con lo elegido. Nada es lo
    /// que tenga puesto su programa; pero si `resumed`, hay que decírselo: en una conversación
    /// empezada sigue con lo de antes.
    pub fn pick(
        &self,
        model: Option<&str>,
        effort: Option<&str>,
        resumed: bool,
    ) -> (Option<String>, Option<String>) {
        let model = model.map(str::trim).filter(|model| !model.is_empty());
        let used = match model {
            Some(model) => self.list.iter().find(|one| one.is(model)),
            None => self.own.as_ref(),
        };
        let own = self.own.as_ref().filter(|_| resumed).map(|own| own.id.as_str());
        let model = used.filter(|_| model.is_some()).map(|used| used.id.as_str()).or(model).or(own);
        let effort = match used {
            // El que ese modelo no admite no se manda: Codex, por ejemplo, lo pediría y fallaría.
            // Y al ponerle modelo se dice siempre, para que sea el que se enseña.
            Some(used) => {
                let chosen = effort.filter(|effort| used.efforts.iter().any(|one| one == effort));
                chosen.or(used.effort.as_deref().filter(|_| model.is_some()))
            }
            None => effort,
        };
        (model.map(Into::into), effort.map(Into::into))
    }

    /// Apunta con qué trabaja si no se le dice nada.
    pub(crate) fn set_own(&mut self, id: String, (effort, efforts): Level) {
        let listed = self.list.iter().find(|one| one.id == id);
        let name = listed.map_or(&id, |one| &one.name).clone();
        self.own = Some(Model { id, name, effort, efforts });
    }
}

impl Model {
    fn is(&self, model: &str) -> bool {
        [&self.id, &self.name].iter().any(|own| own.eq_ignore_ascii_case(model.trim()))
    }
}

/// El razonamiento puesto y los que hay.
pub(crate) type Level = (Option<String>, Vec<String>);

/// Le pregunta a su programa. Vale una `run` sin mensaje.
pub async fn ask(run: &Run) -> Result<Models, Failure> {
    let answer = async {
        match run.agent {
            Agent::Claude => claude(run).await,
            Agent::Gpt => codex(run).await,
            _ => acp::models(run).await,
        }
    };
    timeout(PATIENCE, answer).await.unwrap_or_else(|_| {
        let why = format!("`{}` no contesta.", run.agent.program());
        Err(Failure::new(FailureKind::Other, why))
    })
}

/// Sin las cosas del usuario (sus «hooks», sus servidores…), que se pondrían en marcha para nada.
const CLAUDE: [&str; 8] = [
    "-p",
    "--safe-mode",
    "--no-session-persistence",
    "--verbose",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
];

async fn claude(run: &Run) -> Result<Models, Failure> {
    let mut chat = Chat::open(run, &CLAUDE)?;
    let Some(hello) = chat.control(json!({ "subtype": "initialize" })).await else {
        return Err(chat.explain().await);
    };
    let settings = json!({ "subtype": "get_settings" });
    let own = chat.control(settings.clone()).await.unwrap_or_default();
    // El razonamiento de serie depende del modelo y de lo que tenga puesto el usuario.
    let mut offered = vec![];
    for model in hello["models"].as_array().into_iter().flatten() {
        chat.control(json!({ "subtype": "set_model", "model": model["value"] })).await;
        let applied = chat.control(settings.clone()).await.unwrap_or_default();
        offered.push((model.clone(), applied["applied"]["effort"].clone()));
    }
    chat.close().await;
    Ok(from_claude(&offered, &own))
}

fn from_claude(offered: &[(Value, Value)], own: &Value) -> Models {
    let mut models = Models::default();
    for (one, effort) in offered {
        let Some(id) = text(&one["value"]) else { continue };
        let is_same = |(other, _): &(Value, Value)| {
            other["value"] != one["value"] && other["resolvedModel"] == one["resolvedModel"]
        };
        if id == DEFAULT && offered.iter().any(is_same) {
            continue;
        }
        let shown = text(&one["displayName"]).unwrap_or_else(|| id.clone());
        let name = one["resolvedModel"].as_str().and_then(claude_name);
        // Puede haber dos maneras de usar el mismo, como «opus» y «opusplan».
        let name = name.filter(|name| models.list.iter().all(|other| other.name != *name)).unwrap_or(shown);
        let efforts = sorted(strings(&one["supportedEffortLevels"]));
        models.list.push(Model { id, name, effort: text(effort), efforts });
    }
    if let Some(real) = text(&own["applied"]["model"]) {
        let same = offered.iter().find(|(one, _)| one["resolvedModel"] == *real).map(|(one, _)| one);
        let is_default = |one: &&Value| one["value"] == DEFAULT;
        // Si el usuario no ha puesto ninguno, sigue el que le recomienden: puede cambiar solo.
        let id = text(&own["effective"]["model"]);
        let id =
            id.or_else(|| same.filter(is_default).map(|_| DEFAULT.into())).unwrap_or_else(|| real.clone());
        let efforts = same.map(|one| sorted(strings(&one["supportedEffortLevels"]))).unwrap_or_default();
        let name = claude_name(&real).unwrap_or(real);
        models.own = Some(Model { id, name, effort: text(&own["applied"]["effort"]), efforts });
    }
    models
}

/// Como llama Claude Code al modelo recomendado para la cuenta.
const DEFAULT: &str = "default";

/// "claude-opus-5-6" → "Opus 5.6"
fn claude_name(id: &str) -> Option<String> {
    let (id, long) = id.strip_suffix("[1m]").map_or((id, ""), |id| (id, " (1M)"));
    // Los antiguos llevan la fecha al final.
    let parts = id.strip_prefix("claude-")?.split('-').filter(|part| part.len() < 8);
    let (version, family): (Vec<_>, Vec<_>) =
        parts.partition(|part| part.bytes().all(|c| c.is_ascii_digit()));
    let mut family = family.join(" ");
    family.get_mut(..1)?.make_ascii_uppercase();
    Some(format!("{family} {}{long}", version.join(".")))
}

async fn codex(run: &Run) -> Result<Models, Failure> {
    let mut chat = Chat::open(run, &["app-server"])?;
    let client = json!({ "name": "unified", "title": "Unified", "version": env!("CARGO_PKG_VERSION") });
    if chat.call("initialize", json!({ "clientInfo": client })).await.is_none() {
        return Err(chat.explain().await);
    }
    chat.tell(json!({ "method": "initialized" })).await;
    let config = chat.call("config/read", json!({ "cwd": run.cwd, "includeLayers": false })).await;
    let offered = chat.call("model/list", json!({ "limit": 100 })).await;
    chat.close().await;
    Ok(from_codex(&offered.unwrap_or_default(), &config.unwrap_or_default()["config"]))
}

fn from_codex(offered: &Value, config: &Value) -> Models {
    let offered = offered["data"].as_array().map(Vec::as_slice).unwrap_or_default();
    // El que tenga puesto el usuario vale para todos los modelos que lo admitan.
    let wanted = text(&config["model_reasoning_effort"]);
    let mut models = Models::default();
    for one in offered {
        let Some(id) = text(&one["model"]) else { continue };
        let efforts = one["supportedReasoningEfforts"].as_array().into_iter().flatten();
        let efforts = sorted(efforts.filter_map(|effort| text(&effort["reasoningEffort"])).collect());
        let effort = wanted.clone().filter(|effort| efforts.contains(effort));
        let effort = effort.or_else(|| text(&one["defaultReasoningEffort"]));
        let name = text(&one["displayName"]).unwrap_or_else(|| id.clone());
        models.list.push(Model { id, name, effort, efforts });
    }
    let recommended = || offered.iter().find(|one| one["isDefault"] == true);
    if let Some(id) = text(&config["model"]).or_else(|| text(&recommended()?["model"])) {
        let listed = models.list.iter().find(|one| one.id == id);
        let level = listed.map_or((wanted, vec![]), |one| (one.effort.clone(), one.efforts.clone()));
        models.set_own(id, level);
    }
    models
}

/// Un programa abierto al que se le va preguntando, con un JSON por línea.
pub(crate) struct Chat {
    agent: Agent,
    process: Process,
    input: ChildStdin,
    lines: Split<BufReader<ChildStdout>>,
    errors: JoinHandle<String>,
    asked: u64,
}

impl Chat {
    pub(crate) fn open(run: &Run, args: &[impl AsRef<std::ffi::OsStr>]) -> Result<Self, Failure> {
        let mut process = spawn(run, args, &[])?;
        let child = &mut process.child;
        let input = child.stdin.take().expect("stdin");
        let lines = BufReader::new(child.stdout.take().expect("stdout")).split(b'\n');
        let errors = collect(child.stderr.take().expect("stderr"));
        Ok(Self { agent: run.agent, process, input, lines, errors, asked: 0 })
    }

    pub(crate) fn alive(&mut self) -> bool {
        matches!(self.process.child.try_wait(), Ok(None))
    }

    pub(crate) async fn next(&mut self) -> Option<Value> {
        while let Ok(Some(line)) = self.lines.next_segment().await {
            if let Ok(message) = serde_json::from_slice(&line) {
                return Some(message);
            }
        }
        None
    }

    /// Una pregunta como las entiende Claude Code…
    pub(crate) async fn control(&mut self, request: Value) -> Option<Value> {
        self.asked += 1;
        let id = self.asked.to_string();
        let question = json!({ "type": "control_request", "request_id": id, "request": request });
        let is_answer = |m: &Value| m["type"] == "control_response" && m["response"]["request_id"] == *id;
        Some(self.ask(question, is_answer).await?["response"]["response"].take())
    }

    /// … y como las entiende Codex.
    pub(crate) async fn call(&mut self, method: &str, params: Value) -> Option<Value> {
        self.asked += 1;
        let id = self.asked;
        let question = json!({ "id": id, "method": method, "params": params });
        Some(self.ask(question, |m| m["id"] == id && m["method"].is_null()).await?["result"].take())
    }

    pub(crate) async fn tell(&mut self, message: Value) -> Option<()> {
        self.input.write_all(format!("{message}\n").as_bytes()).await.ok()?;
        self.input.flush().await.ok()
    }

    /// Lo que conteste, o `None` si se ha cerrado.
    async fn ask(&mut self, question: Value, is_answer: impl Fn(&Value) -> bool) -> Option<Value> {
        self.tell(question).await?;
        while let Some(message) = self.next().await {
            if is_answer(&message) {
                return Some(message);
            }
        }
        None
    }

    /// Cerrarle la entrada es decirle que ya está.
    async fn close(mut self) {
        drop(self.input);
        let _ = timeout(Duration::from_secs(3), self.process.child.wait()).await;
    }

    pub(crate) async fn explain(self) -> Failure {
        drop(self.process);
        explain(self.agent, self.errors).await
    }
}

pub(crate) fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(Into::into)
}

fn strings(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(text).collect()
}

pub(crate) fn sorted(mut efforts: Vec<String>) -> Vec<String> {
    efforts.sort_by_key(|effort| SCALE.iter().position(|one| one == effort).unwrap_or(SCALE.len()));
    efforts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "id | nombre | razonamiento de serie | los que admite", y el primero, el que usa.
    fn show(models: &Models) -> Vec<String> {
        let one = |m: &Model| {
            let effort = m.effort.as_deref().unwrap_or("-");
            format!("{} | {} | {effort} | {}", m.id, m.name, m.efforts.join(" "))
        };
        models.own.iter().chain(&models.list).map(one).collect()
    }

    /// Lo que contesta Claude Code 2.1.356, con otros nombres que puede dar.
    #[test]
    fn entiende_a_claude_code() {
        let one = |value: &str, name: &str, real: &str, efforts: &[&str]| {
            let model = json!({ "value": value, "displayName": name, "resolvedModel": real,
                "supportedEffortLevels": efforts });
            (model, efforts.get(1).map_or(Value::Null, |effort| json!(effort)))
        };
        let all = ["low", "medium", "high", "xhigh", "max"];
        let mut offered = vec![
            one("default", "Default (recommended)", "claude-opus-5-6", &all),
            one("opus", "Opus", "claude-opus-5-6", &all),
            one("opus[1m]", "Opus (1M context)", "claude-opus-5-6[1m]", &all),
            one("opusplan", "Opus Plan Mode", "claude-opus-5-6", &all),
            one("haiku", "Haiku", "claude-haiku-4-5-20251001", &[]),
        ];
        let own = |model: Value, real: &str, effort: Value| {
            let applied = json!({ "model": real, "effort": effort });
            json!({ "effective": { "model": model }, "applied": applied })
        };
        let models = from_claude(&offered, &own(Value::Null, "claude-opus-5-6", json!("medium")));
        let expected = [
            "default | Opus 5.6 | medium | low medium high xhigh max",
            "opus | Opus 5.6 | medium | low medium high xhigh max",
            "opus[1m] | Opus 5.6 (1M) | medium | low medium high xhigh max",
            "opusplan | Opus Plan Mode | medium | low medium high xhigh max",
            "haiku | Haiku 4.5 | - | ",
        ];
        assert_eq!(show(&models), expected);

        // Con uno puesto por el usuario, esté o no entre los que ofrece.
        let own_of = |own: &Value| show(&from_claude(&offered, own)).swap_remove(0);
        let mine = own_of(&own(json!("opus"), "claude-opus-5-6", json!("high")));
        assert_eq!(mine, "opus | Opus 5.6 | high | low medium high xhigh max");
        let mine = own_of(&own(json!("claude-opus-4-7"), "claude-opus-4-7", json!("xhigh")));
        assert_eq!(mine, "claude-opus-4-7 | Opus 4.7 | xhigh | ");
        let mine = own_of(&own(Value::Null, "claude-haiku-4-5-20251001", Value::Null));
        assert_eq!(mine, "claude-haiku-4-5-20251001 | Haiku 4.5 | - | ", "puesto en una variable");
        // Una versión que no sepa decir lo que tiene puesto.
        assert_eq!(from_claude(&offered, &Value::Null).own, None);

        offered.remove(1);
        offered.remove(2);
        let models = from_claude(&offered, &Value::Null);
        assert_eq!(show(&models)[0], expected[0], "el recomendado, si no hay otra manera de elegirlo");

        assert_eq!(claude_name("claude-3-5-sonnet-20241022").as_deref(), Some("Sonnet 3.5"));
        assert_eq!(claude_name("us.anthropic.claude-opus-5-6-v1:0"), None);
    }

    /// Lo que contesta Codex 0.179.0.
    #[test]
    fn entiende_a_codex() {
        let one = |model: &str, name: &str, default: bool, efforts: &[&str]| {
            let efforts: Vec<_> = efforts.iter().map(|e| json!({ "reasoningEffort": e })).collect();
            json!({ "id": model, "model": model, "displayName": name, "isDefault": default,
                "defaultReasoningEffort": "low", "supportedReasoningEfforts": efforts })
        };
        let offered = json!({ "data": [
            one("gpt-6.3-astra", "GPT-6.3-Astra", true, &["low", "medium", "high", "ultra"]),
            one("gpt-5.5", "GPT-5.5", false, &["low", "medium"]),
        ] });
        let ask = |model: Value, effort: Value| {
            show(&from_codex(&offered, &json!({ "model": model, "model_reasoning_effort": effort })))
        };
        let astra = "gpt-6.3-astra | GPT-6.3-Astra | low | low medium high ultra";
        let five = "gpt-5.5 | GPT-5.5 | low | low medium";
        assert_eq!(ask(Value::Null, Value::Null), [astra, astra, five]);
        let (high, mine) = (astra.replace("| low |", "| high |"), "el-mio | el-mio | high | ");
        assert_eq!(ask(json!("gpt-5.5"), json!("high")), [five, high.as_str(), five], "si no lo admite, no");
        assert_eq!(ask(json!("el-mio"), json!("high"))[0], mine);
    }

    #[test]
    fn se_pide_lo_que_se_enseña() {
        let model = |id: &str, effort: Option<&str>, efforts: &[&str]| Model {
            id: id.into(),
            name: format!("El {id}"),
            effort: effort.map(Into::into),
            efforts: efforts.iter().map(|effort| (*effort).into()).collect(),
        };
        let list = vec![model("uno", Some("low"), &["low", "high"]), model("dos", None, &[])];
        let models = Models { own: Some(model("suyo", Some("low"), &["low", "high"])), list };
        let ask = |model: Option<&str>, effort: Option<&str>, resumed: bool| {
            let (model, effort) = models.pick(model, effort, resumed);
            format!("{} {}", model.as_deref().unwrap_or("-"), effort.as_deref().unwrap_or("-"))
        };
        assert_eq!(ask(None, None, false), "- -", "lo que tenga puesto en su programa");
        assert_eq!(ask(None, None, true), "suyo low", "en una conversación empezada");
        assert_eq!(ask(None, Some("high"), false), "- high");
        assert_eq!(ask(None, Some("max"), false), "- -");
        assert_eq!(ask(Some("uno"), None, false), "uno low");
        assert_eq!(ask(Some("el UNO "), Some("high"), false), "uno high", "escrito a mano");
        assert_eq!(ask(Some("uno"), Some("max"), false), "uno low", "no lo admite");
        assert_eq!(ask(Some("dos"), Some("high"), true), "dos -", "no tiene");
        assert_eq!(ask(Some("otro"), Some("high"), false), "otro high", "no se sabe: se intenta");
        assert_eq!(ask(Some("  "), None, false), "- -");
    }
}
