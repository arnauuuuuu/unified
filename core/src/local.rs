//! Una IA pequeña en el ordenador del usuario, con Ollama, LM Studio o parecido. No gasta uso de
//! ninguna cuenta: solo dice si un encargo merece repartirse, antes de que nadie se ponga con él.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, ensure};
use reqwest::{Client, StatusCode};
use rustls::crypto::{CryptoProvider, ring};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    agent::{Agent, find_json},
    settings::Settings,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Local {
    /// Dirección del programa que la tiene, como `http://127.0.0.1:11434`.
    pub url: String,
    pub model: String,
}

/// Lo que opina de un encargo.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Advice {
    /// Si merece la pena que trabajen varias.
    pub split: bool,
    /// Quién lo haría mejor sola.
    pub who: Agent,
    /// Una frase para el usuario.
    pub why: String,
}

/// Donde escuchan de serie Ollama y LM Studio.
const SERVERS: [&str; 2] = ["http://127.0.0.1:11434", "http://127.0.0.1:1234"];

/// Con contar además lo que tarda en cargarse: uno de 14B puede llevar un buen rato.
const PATIENCE: Duration = Duration::from_secs(120);

/// Lo que se le cuenta tiene que caber en 4.000 tokens, que es lo que da Ollama de serie.
const ROOM_FOR_REQUEST: usize = 4000;
const ROOM_FOR_FILES: usize = 1800;
const ROOM_FOR_STRENGTHS: usize = 250;

/// Los modelos que hay en `url`; si no se dice, en este ordenador.
pub async fn models(url: Option<&str>) -> Vec<Local> {
    let url = url.map(address).filter(|url| !url.is_empty());
    let (one, other) = match &url {
        Some(url) => (models_in(url).await, vec![]),
        None => tokio::join!(models_in(SERVERS[0]), models_in(SERVERS[1])),
    };
    [one, other].concat()
}

async fn models_in(url: &str) -> Vec<Local> {
    let list = async {
        let request = client()?.get(format!("{url}/v1/models")).timeout(Duration::from_secs(4));
        anyhow::Ok(request.send().await?.error_for_status()?.json::<Value>().await?)
    };
    let list = list.await.unwrap_or_default();
    let mut names: Vec<_> =
        list["data"].as_array().into_iter().flatten().filter_map(|model| model["id"].as_str()).collect();
    // Los que solo sirven para buscar textos parecidos no saben contestar.
    names.retain(|name| !name.contains("embed"));
    names.sort_unstable();
    names.into_iter().map(|model| Local { url: url.into(), model: model.into() }).collect()
}

/// Pregunta si merece la pena repartir `request` entre las de `team`.
pub async fn advise(
    local: &Local,
    request: &str,
    team: &[Agent],
    files: &BTreeSet<String>,
    settings: &Settings,
) -> Result<Advice> {
    let mut body = json!({
        "model": local.model,
        "messages": [{ "role": "user", "content": question(request, team, files, settings) }],
        "temperature": 0,
        "stream": false,
        // Las que piensan antes de contestar tardan mucho más, y para esto no hace falta.
        "reasoning_effort": "none",
        "response_format": {
            "type": "json_schema",
            "json_schema": { "name": "consejo", "strict": true, "schema": schema(team) },
        },
    });
    let url = format!("{}/v1/chat/completions", address(&local.url));
    let (client, mut answer) = (client()?, (StatusCode::BAD_REQUEST, Value::Null));
    for _ in 0..2 {
        let sent = client.post(&url).timeout(PATIENCE).json(&body).send().await;
        let sent = sent.map_err(|e| {
            let why = if e.is_timeout() { "tarda demasiado" } else { "no contesta" };
            anyhow!("{why} en {}", address(&local.url))
        })?;
        answer = (sent.status(), sent.json().await.unwrap_or_default());
        // Hay modelos y programas que no conocen esa opción.
        let without = body.as_object_mut().and_then(|body| body.remove("reasoning_effort"));
        if answer.0 != StatusCode::BAD_REQUEST || without.is_none() {
            break;
        }
    }
    let (status, answer) = answer;
    if !status.is_success() {
        let error = &answer["error"];
        let why = error["message"].as_str().or(error.as_str()).map_or(status.to_string(), Into::into);
        return Err(anyhow!("ha dado este error: {why}"));
    }
    let text = answer["choices"][0]["message"]["content"].as_str().unwrap_or_default();
    let advice = find_json(text).and_then(|json| serde_json::from_value::<Advice>(json).ok());
    let advice = advice.context("no ha contestado lo que se le pedía")?;
    ensure!(team.contains(&advice.who), "ha elegido a una que no va a trabajar");
    Ok(Advice { why: advice.why.trim().into(), ..advice })
}

fn client() -> Result<Client> {
    // Sin algo que cifre no se puede ni crear, aunque la conexión no vaya cifrada. Se pone el mismo
    // que usa Tauri para actualizarse, y así da igual cuál de los dos vaya antes.
    if CryptoProvider::get_default().is_none() {
        #[allow(deprecated)]
        let _ = ring::default_provider().install_default();
    }
    // Es de este ordenador o de casa: el proxy del sistema no sabría llegar.
    Ok(Client::builder().no_proxy().build()?)
}

/// La dirección tal como la escriba el usuario, sin lo que le sobre ni le falte.
fn address(text: &str) -> String {
    let text = text.trim().trim_end_matches('/').trim_end_matches("/v1").trim_end_matches('/');
    if text.is_empty() || text.contains("://") { text.into() } else { format!("http://{text}") }
}

fn question(request: &str, team: &[Agent], files: &BTreeSet<String>, settings: &Settings) -> String {
    let members: Vec<_> = team
        .iter()
        .map(|agent| {
            let strengths = cut(&settings.agents[*agent].strengths, ROOM_FOR_STRENGTHS);
            format!("- {} (`{}`). Se le da mejor: {strengths}", agent.name(), agent.id())
        })
        .collect();
    // Lo que cambia de una vez a otra va al final: lo de antes no tiene que volver a leerlo.
    format!(
        "Decide si un encargo de programación lo hace uno solo de estos asistentes o se reparte entre \
         varios, que trabajarían a la vez, cada uno en su copia del proyecto:\n\n{}\n\n\
         Cada asistente que trabaja gasta dinero, y al final hay que juntar los cambios de todos. Repartir \
         solo compensa si hay dos o más partes GRANDES (cada una, horas de trabajo para una persona) que \
         tocan archivos distintos y no dependen una de otra. Una pregunta, un arreglo, un texto, una sola \
         función o pantalla, o cambios pequeños aunque sean varios, los hace mejor uno solo.\n\n\
         Contesta con un JSON:\n\
         - `parts`: las partes grandes e independientes que tiene, en pocas palabras cada una. Si es una \
         sola cosa, una.\n\
         - `split`: true solo si compensa repartirlo entre varios.\n\
         - `who`: quién lo haría mejor si lo hace uno solo, según lo que se le da mejor.\n\
         - `why`: una frase corta para quien lo ha encargado, en el idioma del encargo, que diga por qué \
         basta con uno o por qué compensa repartirlo.\n\n\
         <archivos>\n{}\n</archivos>\n\n\
         <encargo>\n{}\n</encargo>",
        members.join("\n"),
        outline(files),
        cut(request, ROOM_FOR_REQUEST),
    )
}

/// Los nombres van por orden alfabético porque Ollama no siempre respeta otro, y así primero
/// piensa en las partes y luego decide.
fn schema(team: &[Agent]) -> Value {
    let team: Vec<_> = team.iter().map(|agent| agent.id()).collect();
    json!({
        "type": "object",
        "properties": {
            "parts": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 6 },
            "split": { "type": "boolean" },
            "who": { "type": "string", "enum": team },
            "why": { "type": "string" },
        },
        "required": ["parts", "split", "who", "why"],
        "additionalProperties": false,
    })
}

/// Los archivos del proyecto. Si son muchos, solo las carpetas y cuántos hay en cada una.
fn outline(files: &BTreeSet<String>) -> String {
    let all = files.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
    if files.is_empty() {
        return "(todavía no hay ninguno)".into();
    }
    if all.len() <= ROOM_FOR_FILES {
        return all;
    }
    let by_folder = |depth: usize| {
        let mut folders: BTreeMap<String, usize> = BTreeMap::new();
        for file in files {
            let folders_of = file.split('/').count() - 1;
            let folder: Vec<_> = file.split('/').take(depth.min(folders_of)).collect();
            *folders.entry(folder.join("/")).or_default() += 1;
        }
        let lines = folders.iter().map(|(folder, count)| format!("{folder}/ ({count} archivos)"));
        lines.collect::<Vec<_>>().join("\n")
    };
    let fits = (1..=4).rev().map(by_folder).find(|text| text.len() <= ROOM_FOR_FILES);
    fits.unwrap_or_else(|| cut(&by_folder(1), ROOM_FOR_FILES).into())
}

fn cut(text: &str, room: usize) -> &str {
    &text[..text.floor_char_boundary(room)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entiende_la_direccion_como_se_escriba() {
        for text in ["http://192.168.1.20:11434", "192.168.1.20:11434/", " http://192.168.1.20:11434/v1/ "] {
            assert_eq!(address(text), "http://192.168.1.20:11434");
        }
        assert_eq!(address("  "), "");
    }

    #[test]
    fn de_un_proyecto_enorme_solo_cuenta_las_carpetas() {
        let few: BTreeSet<String> = ["LEEME.md", "src/main.rs"].map(Into::into).into();
        assert_eq!(outline(&few), "LEEME.md\nsrc/main.rs");
        let file = |i: usize| format!("src/zona{}/parte{i}/archivo_con_nombre_largo_{i}.ts", i % 7);
        let many: BTreeSet<String> = (0..5000).map(file).chain(["LEEME.md".into()]).collect();
        let text = outline(&many);
        assert!(text.len() <= ROOM_FOR_FILES && text.contains("src/zona3/ (714 archivos)"), "{text}");
        assert!(text.starts_with("/ (1 archivos)"));
    }

    #[test]
    fn la_pregunta_cabe_en_un_modelo_pequeno() {
        let mut settings = Settings::default();
        for agent in Agent::ALL {
            settings.agents[agent].strengths = "ñandú ".repeat(200);
        }
        let files = (0..5000).map(|i| format!("carpeta{i}/archivo{i}.txt")).collect();
        let text = question(&"Haz esto. ".repeat(3000), &Agent::ALL, &files, &settings);
        assert!(text.len() < 10_000, "son {} bytes", text.len());
    }
}
