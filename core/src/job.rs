//! Un encargo: qué ha pedido el usuario, cómo se reparte y cómo va cada IA.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    agent::{Action, Agent, Each, Failure},
    diff::FileChange,
    mirror::Workspace,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    #[serde(flatten)]
    pub info: JobInfo,
    pub entries: Vec<Entry>,
}

/// Todo menos la conversación, que puede ser larga.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobInfo {
    /// Milisegundos en que se creó: identifica y ordena.
    pub id: String,
    pub project: PathBuf,
    pub title: String,
    #[serde(flatten)]
    pub lanes: Each<Lane>,
    /// Reparto a la espera del visto bueno del usuario.
    pub plan: Option<Plan>,
    #[serde(default)]
    pub pipeline: Option<Pipeline>,
    #[serde(default)]
    pub alternatives: bool,
}

/// Lo que lleva una IA dentro de un encargo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lane {
    pub status: Status,
    /// Cuándo empezó a trabajar, en milisegundos.
    pub since: u64,
    /// Lo último que se le pidió, para poder repetirlo o pasárselo a otra.
    pub order: Option<Order>,
    pub failure: Option<Failure>,
    /// Cambios que aún no están en el proyecto del usuario.
    pub changes: Vec<FileChange>,
    pub workspace: Option<Workspace>,
    pub session: Option<String>,
    /// Con qué modelo y cuánto razonamiento se le ha pedido que trabaje. `None`: los de su programa.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub report: Option<Report>,
    /// El usuario ha descartado sus cambios y ella aún no lo sabe.
    pub discarded: bool,
    /// Hasta cuándo está al corriente de lo que han contado las demás.
    pub heard: u64,
    /// Versiones de las etapas anteriores incluidas en la copia.
    pub inputs: Vec<(Agent, String)>,
    pub review_head: Option<String>,
}

impl Default for Each<Lane> {
    fn default() -> Self {
        Self::new(|_| Lane::default())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Idle,
    Working,
    Done,
    Failed,
}

/// Lo que contó una IA al terminar.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub at: u64,
    pub text: String,
    pub changed_files: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Order {
    /// Un mensaje del usuario. `peers`: las que han recibido el mismo, para comparar.
    Message {
        text: String,
        peers: Vec<Agent>,
    },
    /// Proponer cómo repartirlo entre las de `team`.
    Plan {
        request: String,
        team: Vec<Agent>,
        /// El usuario quiere que trabajen todas, aunque bastara con menos.
        #[serde(default)]
        all: bool,
    },
    Tasks {
        request: String,
        mine: Vec<Task>,
        theirs: Vec<Task>,
    },
    /// Revisar los cambios de `author`, que son los que hay desde `base`.
    Review {
        request: String,
        base: String,
        author: Agent,
    },
    /// Corregir lo que encontró `reviewer`.
    Fix {
        #[serde(default)]
        head: Option<String>,
        review: String,
        reviewer: Agent,
    },
    /// Resolver el choque con lo que ya hay en el proyecto.
    Resolve,
}

impl Order {
    pub fn final_review(&self) -> bool {
        matches!(self, Order::Tasks { mine, .. } if mine.first().is_some_and(|t| t.stage == FINAL_REVIEW))
    }

    /// Si deja cambios en su copia, o solo mira.
    pub fn edits(&self) -> bool {
        !self.final_review() && !matches!(self, Order::Plan { .. } | Order::Review { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub summary: String,
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub request: String,
    /// Entre quiénes se podía repartir.
    #[serde(default)]
    pub team: Vec<Agent>,
    /// Quién lo propone. `None`: la IA local.
    #[serde(default)]
    pub by: Option<Agent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pipeline {
    pub request: String,
    pub tasks: Vec<Task>,
    pub current: u8,
}

pub const FINAL_REVIEW: u8 = 7;

fn first_stage() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    #[serde(default = "first_stage")]
    pub stage: u8,
    pub agent: Agent,
    pub title: String,
    pub instructions: String,
}

/// Una línea de la conversación.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    /// De quién es. `None`: de todas.
    pub lane: Option<Agent>,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub participants: Vec<Agent>,
    /// En una entrega, el trabajo de cada una, para devolvérselo si se deshace.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivered: Vec<Delivered>,
    #[serde(flatten)]
    pub content: Content,
}

/// El trabajo de una IA en una entrega: lo que va de `base` a `head`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Delivered {
    pub agent: Agent,
    pub base: String,
    pub head: String,
    #[serde(default)]
    pub inputs: Vec<(Agent, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Request {
        text: String,
        to: Vec<Agent>,
    },
    Tasks {
        tasks: Vec<Task>,
    },
    Message {
        text: String,
    },
    Action(Action),
    Notice {
        text: String,
    },
    /// Lo que piensa esta IA del trabajo de `author`.
    Review {
        text: String,
        author: Agent,
    },
    /// Cambios llevados al proyecto del usuario.
    Applied {
        before: String,
        after: String,
        files: usize,
        undone: bool,
    },
    Failure(Failure),
}

/// Pone al día un encargo guardado por Unified 0.1, en el que solo podían estar Claude y GPT.
pub fn upgrade(job: &mut Value) {
    if !job.is_object() {
        return; // No es un encargo: ya fallará al leerlo.
    }
    let other = |agent: &str| if agent == "claude" { "gpt" } else { "claude" };
    let both = json!(["claude", "gpt"]);
    let add = |place: &mut Value, key: &str, value: Value| {
        if place.get(key).is_none() {
            place[key] = value;
        }
    };
    for agent in ["claude", "gpt"] {
        let order = &mut job[agent]["order"];
        match order["type"].as_str() {
            Some("message") => {
                let peers = if order["shared"] == true { json!([other(agent)]) } else { json!([]) };
                add(order, "peers", peers);
            }
            Some("plan") => {
                add(order, "team", both.clone());
                if job["plan"].is_object() {
                    add(&mut job["plan"], "by", json!(agent));
                }
            }
            Some("review") => add(order, "author", json!(other(agent))),
            Some("fix") => add(order, "reviewer", json!(other(agent))),
            _ => {}
        }
    }
    if job["plan"].is_object() {
        add(&mut job["plan"], "team", both.clone());
    }
    for entry in job["entries"].as_array_mut().into_iter().flatten() {
        let lane = entry["lane"].as_str().map(str::to_owned);
        match (entry["type"].as_str(), lane) {
            (Some("request"), lane) => add(entry, "to", lane.map_or(both.clone(), |lane| json!([lane]))),
            (Some("review"), Some(lane)) => add(entry, "author", json!(other(&lane))),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abre_los_encargos_de_la_primera_version() {
        let lane = |order: Value| json!({ "status": "done", "since": 5, "order": order, "session": "s" });
        let mut saved = json!({
            "id": "1", "project": "/tienda", "title": "Una tienda",
            "claude": lane(json!({ "type": "message", "text": "Hola", "shared": true })),
            "gpt": lane(json!({ "type": "review", "request": "Hola", "base": "abc" })),
            "plan": { "summary": "Así", "tasks": [], "request": "Hola" },
            "entries": [
                { "id": 1, "lane": null, "at": 1, "type": "request", "text": "Hola" },
                { "id": 2, "lane": "claude", "at": 2, "type": "request", "text": "Sigue" },
                { "id": 3, "lane": "gpt", "at": 3, "type": "review", "text": "Todo bien." }
            ]
        });
        upgrade(&mut saved);
        let job: Job = serde_json::from_value(saved.clone()).unwrap();
        let (claude, gpt) = (Agent::Claude, Agent::Gpt);
        let order = |agent: Agent| job.info.lanes[agent].order.clone().unwrap();
        assert_eq!(order(claude), Order::Message { text: "Hola".into(), peers: vec![gpt] });
        assert!(matches!(order(gpt), Order::Review { author: Agent::Claude, .. }));
        assert_eq!(job.info.plan.as_ref().unwrap().team, [claude, gpt]);
        let contents: Vec<_> = job.entries.iter().map(|entry| entry.content.clone()).collect();
        assert_eq!(contents[0], Content::Request { text: "Hola".into(), to: vec![claude, gpt] });
        assert_eq!(contents[1], Content::Request { text: "Sigue".into(), to: vec![claude] });
        assert_eq!(contents[2], Content::Review { text: "Todo bien.".into(), author: claude });
        assert_eq!(job.info.lanes[Agent::Kimi].status, Status::Idle);

        // Una vez al día no cambia nada, y se guarda y se lee igual.
        let again = serde_json::to_value(&job).unwrap();
        let mut upgraded = again.clone();
        upgrade(&mut upgraded);
        assert_eq!(upgraded, again);
    }
}
