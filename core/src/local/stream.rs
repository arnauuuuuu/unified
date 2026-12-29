//! Chat Completions (SSE) y Ollama (JSON por línea). Solo se anticipa el mensaje legible.
use super::*;
use crate::agent::Update;

#[derive(Default)]
struct Stream {
    content: String,
    last: Option<std::time::Instant>,
    shown: usize,
    done: bool,
    truncated: bool,
}

impl Stream {
    fn line(&mut self, line: &str, show: bool, on: &mut (dyn FnMut(Update) + Send)) -> Result<()> {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with([':', '#'])
            || line.starts_with("event:")
            || line.starts_with("id:")
        {
            return Ok(());
        }
        let data = line.strip_prefix("data:").unwrap_or(line).trim();
        if data == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let event: Value = serde_json::from_str(data).context("Fragmento de respuesta local inválido")?;
        if let Some(error) = event.get("error") {
            return Err(anyhow!("Error del servidor local: {error}"));
        }
        let choice = &event["choices"][0];
        let reason = choice["finish_reason"].as_str().or_else(|| event["done_reason"].as_str());
        self.done |= event["done"] == true || reason.is_some();
        self.truncated |= reason == Some("length");
        let delta = choice["delta"]["content"]
            .as_str()
            .or_else(|| event["message"]["content"].as_str())
            .unwrap_or_default();
        if delta.is_empty() {
            return Ok(());
        }
        self.content.push_str(delta);
        ensure!(self.content.len() <= 8 * 1024 * 1024, "Respuesta local demasiado larga");
        if show
            && self.last.is_none_or(|at| at.elapsed() >= Duration::from_millis(100))
            && let Some(message) = visible(&self.content)
            && message.len() > self.shown
        {
            self.shown = message.len();
            self.last = Some(std::time::Instant::now());
            on(Update::Preview(message));
        }
        Ok(())
    }
}

// El modelo puede estar a mitad de una secuencia escapada. Nunca enseñar files ni read.
fn visible(text: &str) -> Option<String> {
    let s = text.trim_start();
    if s.starts_with(['`', '<', '[']) {
        return None;
    }
    if !s.starts_with('{') {
        return Some(s.to_owned());
    }
    let s = s[1..].trim_start().strip_prefix("\"message\"")?.trim_start().strip_prefix(':')?.trim_start();
    let mut decoder = serde_json::Deserializer::from_str(s).into_iter::<String>();
    if let Some(Ok(message)) = decoder.next() {
        return Some(message);
    }
    serde_json::from_str(&format!("{s}\"")).ok()
}

pub(super) async fn ask(
    client: &Client,
    url: &str,
    model: &str,
    messages: &[Value],
    show: bool,
    on: &mut (dyn FnMut(Update) + Send),
) -> Result<(String, bool)> {
    let base = url.trim_end_matches("/v1/chat/completions");
    let mut native = base.ends_with(":11434");
    let mut stream = true;
    let mut json_mode = true;
    let mut response = loop {
        let mut body = json!({"model":model,"messages":messages,"stream":stream});
        let endpoint = if native {
            body["keep_alive"] = json!("10m");
            body["format"] = json!("json");
            format!("{base}/api/chat")
        } else {
            if json_mode {
                body["response_format"] = json!({"type":"json_object"});
            }
            url.to_owned()
        };
        let r = client
            .post(endpoint)
            .timeout(Duration::from_secs(300))
            .json(&body)
            .send()
            .await
            .context("Comprueba que el servidor local esté encendido")?;
        if native && r.status() == StatusCode::NOT_FOUND {
            native = false;
            continue;
        }
        if stream && matches!(r.status(), StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY) {
            if !native && json_mode {
                json_mode = false;
            } else {
                stream = false;
            }
            continue;
        }
        break r.error_for_status()?;
    };
    let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if !stream || kind.contains("application/json") {
        let value = response.json::<Value>().await?;
        return complete(&value);
    }
    let mut pending = Vec::new();
    let mut state = Stream::default();
    while let Some(bytes) = response.chunk().await? {
        pending.extend_from_slice(&bytes);
        ensure!(pending.len() <= 8 * 1024 * 1024, "Respuesta local demasiado larga");
        let mut start = 0;
        for (i, &byte) in pending.iter().enumerate() {
            if byte != b'\n' {
                continue;
            }
            let line = std::str::from_utf8(&pending[start..i])?;
            if !native
                && line.trim_start().starts_with('{')
                && let Ok(v) = serde_json::from_str::<Value>(line)
                && v["choices"][0]["message"].is_object()
            {
                return complete(&v);
            }
            state.line(line, show, on)?;
            if state.done {
                break;
            }
            start = i + 1;
        }
        if state.done {
            break;
        }
        pending.drain(..start);
    }
    if !state.done && !pending.is_empty() {
        if !native
            && let Ok(v) = serde_json::from_slice::<Value>(&pending)
            && v["choices"][0]["message"].is_object()
        {
            return complete(&v);
        }
        state.line(std::str::from_utf8(&pending)?, show, on)?;
    }
    ensure!(state.done && !state.content.is_empty(), "El servidor local interrumpió la respuesta");
    Ok((state.content, state.truncated))
}

fn complete(v: &Value) -> Result<(String, bool)> {
    let choice = &v["choices"][0];
    let text = choice["message"]["content"]
        .as_str()
        .or_else(|| v["message"]["content"].as_str())
        .context("Falta la respuesta del modelo local")?;
    Ok((text.into(), choice["finish_reason"] == "length" || v["done_reason"] == "length"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ollama_y_sse_muestran_solo_texto() {
        for ollama in [true, false] {
            let mut state = Stream::default();
            let mut events = vec![];
            for delta in [r#"{"message":"¡H"#, r#"ola!","files":{"dato":"oculto"}}"#] {
                let frame = if ollama {
                    json!({"message":{"content":delta},"done":false}).to_string()
                } else {
                    format!("data: {}", json!({"choices":[{"delta":{"content":delta}}]}))
                };
                state.line(&frame, true, &mut |e| events.push(e)).unwrap();
            }
            state.line(if ollama { r#"{"done":true}"# } else { "data: [DONE]" }, true, &mut |_| {}).unwrap();
            assert!(state.done);
            assert_eq!(events[0], Update::Preview("¡H".into()));
            assert_eq!(visible(&state.content).unwrap(), "¡Hola!");
            assert!(visible(r#"{"files":{"x":"oculto"}}"#).is_none());
        }
    }
}
