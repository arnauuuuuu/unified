//! CLI interactivos. Solo se conserva una conversación si no ha lanzado herramientas.
use crate::{
    agent::{self, Access, Agent, Failure, FailureKind, Finished, Parser, Run, Update},
    claude, codex,
    models::{Chat, Models},
};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(crate) struct Preview {
    text: String,
    last: Option<Instant>,
}

impl Preview {
    pub fn append(&mut self, delta: &str) -> Option<Update> {
        self.text.push_str(delta);
        if self.last.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) || self.text.trim().is_empty()
        {
            return None;
        }
        self.last = Some(Instant::now());
        Some(Update::Preview(self.text.clone()))
    }
}

pub fn modern(agent: Agent, version: Option<&str>) -> bool {
    let mut parts = version.unwrap_or_default().split('.').map(|s| s.parse::<u32>());
    let (Some(Ok(major)), Some(Ok(minor))) = (parts.next(), parts.next()) else { return false };
    match agent {
        Agent::Claude => (major, minor) >= (2, 1),
        Agent::Gpt => (major, minor) >= (0, 172),
        _ => false,
    }
}

pub fn supported(run: &Run, version: Option<&str>) -> bool {
    run.access == Access::Work && run.schema.is_none() && modern(run.agent, version)
}

struct Idle {
    chat: Chat,
    session: String,
    config: Run,
    since: Instant,
}

type Cache = HashMap<(String, Agent), Idle>;
#[derive(Default)]
pub struct Pool(Arc<Mutex<Cache>>);
type Sink<'a> = dyn FnMut(Update) + Send + 'a;
type Answer = Result<Finished, Failure>;

impl Pool {
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
    pub fn remove(&self, id: &str) {
        self.0.lock().unwrap().retain(|(job, _), _| job != id);
    }
    fn park(&self, key: (String, Agent), chat: Chat, session: String, mut config: Run) {
        config.prompt = String::new();
        let since = Instant::now();
        let mut cache = self.0.lock().unwrap();
        if cache.len() >= 2
            && let Some(old) = cache.iter().min_by_key(|(_, v)| v.since).map(|(k, _)| k.clone())
        {
            cache.remove(&old);
        }
        cache.insert(key.clone(), Idle { chat, session, config, since });
        let weak = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(120)).await;
            if let Some(cache) = weak.upgrade() {
                let mut cache = cache.lock().unwrap();
                if cache.get(&key).is_some_and(|v| v.since == since) {
                    cache.remove(&key);
                }
            }
        });
    }

    pub async fn run(
        &self,
        id: &str,
        run: &Run,
        models: &Models,
        stop: &CancellationToken,
        on: &mut Sink<'_>,
    ) -> Answer {
        let result = tokio::select! {
            biased;
            _=stop.cancelled()=>return Err(Failure::stopped()),
            result=self.interactive(id,run,models,on)=>result,
        };
        match result {
            // Si el protocolo no está disponible, aún no se ha enviado el encargo.
            None => agent::run(run, stop, on).await,
            Some(Err(e)) if e.kind == FailureKind::NoAutoMode => {
                on(Update::Notice(e.message));
                agent::attempt(run, false, stop, on).await
            }
            Some(result) => result,
        }
    }

    async fn interactive(&self, id: &str, run: &Run, models: &Models, on: &mut Sink<'_>) -> Option<Answer> {
        let key = (id.to_owned(), run.agent);
        let idle = self.0.lock().unwrap().remove(&key).filter(|v| {
            let old = &v.config;
            run.session.as_ref() == Some(&v.session)
                && old.cwd == run.cwd
                && old.path == run.path
                && old.program == run.program
                && old.model == run.model
                && old.effort == run.effort
        });
        let (mut chat, mut session) = match idle.and_then(|mut v| v.chat.alive().then_some(v)) {
            Some(v) => (v.chat, Some(v.session)),
            _ => tokio::time::timeout(Duration::from_secs(30), connect(run)).await.ok()??,
        };
        let mut used = false;
        let result = if run.agent == Agent::Claude {
            let input = json!({"type":"user","message":{"role":"user","content":run.prompt},"parent_tool_use_id":null});
            if chat.tell(input).await.is_none() {
                return Some(Err(chat.explain().await));
            }
            let mut parser = claude::Events::new(run, true);
            loop {
                let Some(event) = chat.next().await else { return Some(Err(chat.explain().await)) };
                used |= event["message"]["content"]
                    .as_array()
                    .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_use"));
                match parser.line(&event) {
                    Err(e) => break Err(e),
                    Ok(updates) => {
                        for update in updates {
                            if let Update::Session(s) = &update {
                                session = Some(s.clone());
                            }
                            on(update);
                        }
                    }
                }
                if let Some(result) = parser.end() {
                    break result;
                }
            }
        } else {
            let thread = session.as_deref()?;
            on(Update::Session(thread.into()));
            gpt(&mut chat, run, thread, &mut used, on).await
        };
        if !used
            && result.is_ok()
            && let Some(session) = session
        {
            let mut config = run.clone();
            (config.model, config.effort) = models.pick(run.model.as_deref(), run.effort.as_deref(), true);
            self.park(key, chat, session, config);
        }
        Some(result)
    }
}

async fn connect(run: &Run) -> Option<(Chat, Option<String>)> {
    if run.agent == Agent::Claude {
        let mut args = claude::args(run, true);
        args.extend(["--input-format".into(), "stream-json".into()]);
        let mut chat = Chat::open(run, &args).ok()?;
        chat.control(json!({"subtype":"initialize"})).await?.as_object()?;
        return Some((chat, run.session.clone()));
    }
    let mut chat = Chat::open(run, &["app-server"]).ok()?;
    chat.call("initialize", json!({"clientInfo":{"name":"unified","version":env!("CARGO_PKG_VERSION")}}))
        .await?["userAgent"]
        .as_str()?;
    chat.tell(json!({"method":"initialized"})).await?;
    let mut params = json!({"cwd":run.cwd,"sandbox":"workspace-write","approvalPolicy":"on-request","approvalsReviewer":"auto_review","model":run.model});
    #[cfg(windows)]
    if !codex::chooses_sandbox(&codex::user_config()) {
        params["config"] = json!({"windows.sandbox":"unelevated"});
    }
    let method = if let Some(id) = &run.session {
        params["threadId"] = json!(id);
        "thread/resume"
    } else {
        "thread/start"
    };
    let response = chat.call(method, params).await?;
    if response["sandbox"]["type"] != "workspaceWrite" || response["approvalsReviewer"] != "auto_review" {
        return None;
    }
    let id = response["thread"]["id"].as_str()?.to_owned();
    if run.session.as_ref().is_some_and(|expected| expected != &id) {
        return None;
    }
    Some((chat, Some(id)))
}

fn failed(text: &str) -> Failure {
    Failure::new(agent::classify(text).unwrap_or(FailureKind::Other), text)
}

async fn gpt(chat: &mut Chat, run: &Run, thread: &str, used: &mut bool, on: &mut Sink<'_>) -> Answer {
    let params = json!({"threadId":thread,"input":[{"type":"text","text":run.prompt}],"model":run.model,"effort":run.effort});
    let closed = || failed("Codex se cerró durante el encargo.");
    chat.tell(json!({"id":"work","method":"turn/start","params":params})).await.ok_or_else(closed)?;
    let mut parser = codex::Events::new(run);
    let mut preview = Preview::default();
    let mut turn = None;
    while let Some(event) = chat.next().await {
        if event["id"] == "work" && event["method"].is_null() {
            if let Some(error) = event["error"]["message"].as_str() {
                return Err(failed(error));
            }
            turn = event["result"]["turn"]["id"].as_str().map(str::to_owned);
            continue;
        }
        if !event["id"].is_null() && event["method"].is_string() {
            // No autorizar peticiones que el revisor automático no haya resuelto.
            *used = true;
            chat.tell(json!({"id":event["id"],"error":{"code":-32601,"message":"Unsupported request"}}))
                .await
                .ok_or_else(closed)?;
            continue;
        }
        let p = &event["params"];
        if p["threadId"] != thread {
            continue;
        }
        let current = p["turnId"].as_str().or_else(|| p["turn"]["id"].as_str());
        if let (Some(expected), Some(actual)) = (turn.as_deref(), current)
            && expected != actual
        {
            continue;
        }
        match event["method"].as_str() {
            Some("item/agentMessage/delta") => {
                if let Some(delta) = p["delta"].as_str()
                    && let Some(part) = preview.append(delta)
                {
                    on(part);
                }
            }
            Some("item/started" | "item/completed") => {
                let done = event["method"] == "item/completed";
                let item = &p["item"];
                let kind = match item["type"].as_str() {
                    Some("agentMessage") if done => {
                        preview = Preview::default();
                        "agent_message"
                    }
                    Some("agentMessage" | "userMessage" | "reasoning" | "plan") => continue,
                    Some("commandExecution") => "command_execution",
                    Some("fileChange") => "file_change",
                    Some("mcpToolCall") => "mcp_tool_call",
                    Some("webSearch") => "web_search",
                    _ => {
                        *used = true;
                        continue;
                    }
                };
                *used |= kind != "agent_message";
                let mut converted = item.clone();
                converted["type"] = json!(kind);
                converted["aggregated_output"] = item["aggregatedOutput"].clone();
                if !done {
                    converted["status"] = json!("in_progress");
                }
                parser.item(&converted).into_iter().for_each(&mut *on);
            }
            Some("error") if p["willRetry"] == true => {
                on(Update::Retrying(p["error"]["message"].as_str().unwrap_or("Reintentando…").into()))
            }
            Some("turn/completed") => {
                if p["turn"]["status"] != "completed" {
                    return Err(failed(
                        p["turn"]["error"]["message"].as_str().unwrap_or("Codex interrumpió el encargo."),
                    ));
                }
                parser.line(&json!({"type":"turn.completed"}))?;
                return parser.end().unwrap();
            }
            _ => {}
        }
    }
    Err(closed())
}
