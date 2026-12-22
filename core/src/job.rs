//! Un encargo: qué ha pedido el usuario, cómo se reparte y cómo va cada IA.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{
    agent::{Action, Agent, Failure},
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
    pub claude: Lane,
    pub gpt: Lane,
    /// Reparto a la espera del visto bueno del usuario.
    pub plan: Option<Plan>,
}

/// Una de las dos IA dentro de un encargo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lane {
    pub status: Status,
    /// Cuándo empezó a trabajar, en milisegundos.
    pub since: u64,
    /// Lo último que se le pidió, para poder repetirlo o pasárselo a la otra.
    pub order: Option<Order>,
    pub failure: Option<Failure>,
    /// Cambios que aún no están en el proyecto del usuario.
    pub changes: Vec<FileChange>,
    pub workspace: Option<Workspace>,
    pub session: Option<String>,
    pub report: Option<Report>,
    /// El usuario ha descartado sus cambios y ella aún no lo sabe.
    pub discarded: bool,
    /// Hasta qué informe de la otra está al corriente.
    pub heard: u64,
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
    /// Un mensaje del usuario. `shared`: la otra ha recibido el mismo, para comparar.
    Message {
        text: String,
        shared: bool,
    },
    Plan {
        request: String,
    },
    Tasks {
        request: String,
        mine: Vec<Task>,
        theirs: Vec<Task>,
    },
    /// Revisar los cambios de la otra, que son los que hay desde `base`.
    Review {
        request: String,
        base: String,
    },
    /// Corregir lo que encontró la otra.
    Fix {
        review: String,
    },
    /// Resolver el choque con lo que ya hay en el proyecto.
    Resolve,
}

impl Order {
    /// Si deja cambios en su copia, o solo mira.
    pub fn edits(&self) -> bool {
        !matches!(self, Order::Plan { .. } | Order::Review { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub summary: String,
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub request: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub agent: Agent,
    pub title: String,
    pub instructions: String,
}

/// Una línea de la conversación.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    /// De quién es. `None`: de las dos.
    pub lane: Option<Agent>,
    pub at: u64,
    #[serde(flatten)]
    pub content: Content,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Request {
        text: String,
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
    /// Lo que piensa esta IA del trabajo de la otra.
    Review {
        text: String,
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

impl JobInfo {
    pub fn lane(&self, agent: Agent) -> &Lane {
        match agent {
            Agent::Claude => &self.claude,
            Agent::Gpt => &self.gpt,
        }
    }

    pub fn lane_mut(&mut self, agent: Agent) -> &mut Lane {
        match agent {
            Agent::Claude => &mut self.claude,
            Agent::Gpt => &mut self.gpt,
        }
    }
}
