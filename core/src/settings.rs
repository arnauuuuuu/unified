//! Ajustes del usuario. Se guardan en `ajustes.json`, en la carpeta de datos.

use std::{io::Write, path::Path, path::PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::agent::Agent;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub claude: AgentSettings,
    pub gpt: AgentSettings,
    /// Quién propone el reparto de tareas.
    pub planner: Agent,
    /// Enseñar el reparto y esperar el visto bueno antes de empezar.
    pub confirm_plan: bool,
    /// Archivos que git ignora pero que hacen falta para trabajar (`.env`…).
    pub copy: Vec<String>,
    /// Carpetas pesadas que git ignora: se enlazan en vez de copiarse.
    pub link: Vec<String>,
    pub last_project: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Qué se le da mejor, con palabras. Lo lee quien reparte.
    pub strengths: String,
    /// `None`: el modelo que tenga configurado su programa.
    pub model: Option<String>,
    /// Ruta del programa, si no está donde se espera.
    pub program: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        let strengths = |text: &str| AgentSettings { strengths: text.into(), ..Default::default() };
        Self {
            claude: strengths(
                "Diseñar la solución y los cambios que cruzan muchos archivos. Interfaz, textos y \
                 documentación. Refactorizar sin romper nada.",
            ),
            gpt: strengths(
                "Lógica y algoritmos delicados. Dar con la causa de errores difíciles. Pruebas \
                 automáticas, rendimiento y seguridad.",
            ),
            planner: Agent::Claude,
            confirm_plan: true,
            copy: [".env", ".env.local", ".claude/settings.local.json"].map(Into::into).into(),
            link: ["node_modules", ".venv"].map(Into::into).into(),
            last_project: None,
        }
    }
}

impl Settings {
    pub fn of(&self, agent: Agent) -> &AgentSettings {
        match agent {
            Agent::Claude => &self.claude,
            Agent::Gpt => &self.gpt,
        }
    }

    pub fn load(file: &Path) -> Result<Self> {
        match std::fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("El archivo de ajustes está mal escrito: {}", file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("No se puede leer {}", file.display())),
        }
    }

    pub fn save(&self, file: &Path) -> Result<()> {
        write_atomic(file, &serde_json::to_vec_pretty(self)?)
    }
}

/// Escribe entero o nada: un corte a medias no deja el archivo roto.
pub(crate) fn write_atomic(file: &Path, content: &[u8]) -> Result<()> {
    let dir = file.parent().context("ruta sin carpeta")?;
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(content)?;
    temp.persist(file).with_context(|| format!("No se puede escribir {}", file.display()))?;
    Ok(())
}
