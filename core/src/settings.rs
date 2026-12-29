//! Ajustes del usuario. Se guardan en `ajustes.json`, en la carpeta de datos.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    agent::{Agent, Each},
    disk,
    local::Local,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(flatten)]
    pub agents: Each<AgentSettings>,
    /// Las que el usuario tiene y quiere usar.
    pub team: Vec<Agent>,
    /// Quién propone el reparto de tareas, si está entre las que van a trabajar.
    pub planner: Agent,
    /// Una IA en el ordenador del usuario, que dice gratis si merece la pena repartir.
    pub local: Option<Local>,
    /// Enseñar el reparto y esperar el visto bueno antes de empezar.
    pub confirm_plan: bool,
    /// Archivos que git ignora pero que hacen falta para trabajar (`.env`…).
    pub copy: Vec<String>,
    /// Carpetas pesadas que git ignora: se enlazan en vez de copiarse.
    pub link: Vec<String>,
    /// Ajustes de las copias nuevas, por ruta canónica.
    pub profiles: BTreeMap<PathBuf, CopyProfile>,
    pub last_project: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Qué se le da mejor, con palabras. Lo lee quien reparte.
    pub strengths: String,
    /// `None`: el modelo que tenga configurado su programa.
    pub model: Option<String>,
    /// Cuánto razona. `None`: lo de serie en ese modelo.
    pub effort: Option<String>,
    /// Ruta del programa, si no está donde se espera.
    pub program: Option<PathBuf>,
    pub endpoint: Option<String>,
}

pub(crate) const DEFAULT_COPY: [&str; 3] = [".env", ".env.local", ".claude/settings.local.json"];
pub(crate) const DEFAULT_LINK: [&str; 2] = ["node_modules", ".venv"];

impl Default for Settings {
    fn default() -> Self {
        Self {
            agents: Each::default(),
            team: vec![Agent::Claude, Agent::Gpt],
            planner: Agent::Claude,
            local: None,
            confirm_plan: true,
            copy: DEFAULT_COPY.map(Into::into).into(),
            link: DEFAULT_LINK.map(Into::into).into(),
            profiles: BTreeMap::new(),
            last_project: None,
        }
    }
}

impl Default for Each<AgentSettings> {
    fn default() -> Self {
        Self::new(|agent| {
            let strengths = match agent {
                Agent::Claude => {
                    "Diseñar la solución y los cambios que cruzan muchos archivos. Interfaz, textos y \
                     documentación. Refactorizar sin romper nada."
                }
                Agent::Gpt => {
                    "Lógica y algoritmos delicados. Dar con la causa de errores difíciles. Pruebas \
                     automáticas, rendimiento y seguridad."
                }
                Agent::Gemini => {
                    "Entender de una vez proyectos muy grandes. Trabajar a partir de imágenes y diseños. \
                     Buscar en internet."
                }
                Agent::Grok => {
                    "Ir rápido en cambios pequeños y bien definidos. Estar al día de lo que ha salido hace \
                     poco."
                }
                Agent::Kimi => "Páginas e interfaces vistosas. Tareas largas de muchos pasos parecidos.",
                Agent::Local1 | Agent::Local2 | Agent::Local(_) => {
                    "Leer y editar texto y ejecutar pruebas con permiso."
                }
                Agent::Mistral => {
                    "Cambios concretos, scripts y traducciones, sobre todo entre lenguas europeas."
                }
            };
            AgentSettings { strengths: strengths.into(), ..Default::default() }
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyProfile {
    pub copy: Vec<String>,
    pub link: Vec<String>,
}

impl Settings {
    pub fn profile(&self, project: &Path) -> CopyProfile {
        self.profiles
            .get(project)
            .cloned()
            .unwrap_or_else(|| CopyProfile { copy: self.copy.clone(), link: self.link.clone() })
    }

    /// Quién reparte cuando van a trabajar estas.
    pub fn planner_among(&self, team: &[Agent]) -> Agent {
        if team.contains(&self.planner) { self.planner } else { *team.first().unwrap_or(&self.planner) }
    }

    /// Si el archivo está dañado, aprovecha lo que se entienda, guarda aparte el original y devuelve
    /// además un aviso para el usuario.
    pub fn load(file: &Path) -> Result<(Self, Option<String>)> {
        let text = match std::fs::read(file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Self::default(), None)),
            Err(e) => return Err(e).with_context(|| format!("No se puede leer {}", file.display())),
        };
        if let Ok(settings) = serde_json::from_slice(&text) {
            return Ok((settings, None));
        }
        let aside = file.with_extension("dañado.json");
        std::fs::copy(file, &aside).with_context(|| {
            format!("No se puede apartar el archivo de ajustes dañado {}", file.display())
        })?;
        let settings = Self::salvage(&text)?;
        settings.save(file)?;
        let notice = format!(
            "El archivo de ajustes estaba dañado. Se ha conservado lo que se entendía y lo demás vuelve a estar \
             como al principio. El original está en {}.",
            aside.display()
        );
        Ok((settings, Some(notice)))
    }

    /// Ajuste por ajuste: uno que no se entienda no estropea los demás.
    fn salvage(text: &[u8]) -> Result<Self> {
        let mut good = serde_json::to_value(Self::default())?;
        let Ok(Value::Object(found)) = serde_json::from_slice(text) else { return Ok(Self::default()) };
        for (key, mut value) in found {
            if key == "team"
                && let Some(team) = value.as_array_mut()
            {
                // Puede venir de una versión posterior, con una IA que esta no conoce.
                team.retain(|agent| Agent::deserialize(agent).is_ok());
                if team.is_empty() {
                    continue;
                }
            }
            let mut next = good.clone();
            next[key] = value;
            if serde_json::from_value::<Self>(next.clone()).is_ok() {
                good = next;
            }
        }
        Ok(serde_json::from_value(good)?)
    }

    pub fn save(&self, file: &Path) -> Result<()> {
        disk::write(file, &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abre_los_ajustes_de_la_primera_version() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ajustes.json");
        let old = r#"{"claude":{"strengths":"Lo mío"},"gpt":{"model":"gpt-6"},"planner":"gpt"}"#;
        std::fs::write(&file, old).unwrap();
        let (settings, notice) = Settings::load(&file).unwrap();
        assert_eq!(notice, None);
        assert_eq!(settings.team, [Agent::Claude, Agent::Gpt], "las demás no salen si no se piden");
        assert_eq!(settings.agents.claude.strengths, "Lo mío");
        assert_eq!(settings.agents.gpt.model.as_deref(), Some("gpt-6"));
        assert_eq!(settings.agents.grok, Each::<AgentSettings>::default().grok);
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file).unwrap(), (settings, None));
    }

    #[test]
    fn unos_ajustes_danados_no_impiden_abrir_y_se_aprovecha_lo_que_se_entiende() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ajustes.json");
        for broken in ["", "[]", "{\"team\":[\"cla"] {
            std::fs::write(&file, broken).unwrap();
            let (settings, notice) = Settings::load(&file).unwrap();
            assert_eq!(settings, Settings::default(), "{broken}");
            assert!(notice.is_some());
            assert_eq!(std::fs::read_to_string(file.with_extension("dañado.json")).unwrap(), broken);
            assert_eq!(Settings::load(&file).unwrap(), (settings, None), "queda arreglado");
        }
        let newer = r#"{"team":["claude","nueva","kimi"],"planner":"nueva","confirm_plan":false,"copy":7}"#;
        std::fs::write(&file, newer).unwrap();
        let settings = Settings::load(&file).unwrap().0;
        assert_eq!(settings.team, [Agent::Claude, Agent::Kimi]);
        assert_eq!((settings.planner, settings.confirm_plan), (Agent::Claude, false));
        assert_eq!(settings.copy, DEFAULT_COPY);
    }
}
