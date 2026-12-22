//! El motor: recibe órdenes del usuario, pone a trabajar a las dos IA y avisa de todo.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::{
    agent::{
        self, Access, Action, ActionKind, ActionState, Agent, Failure, FailureKind, Finished, Run, Update,
    },
    diff::{FileChange, FileDiff},
    job::{Content, Entry, Job, JobInfo, Lane, Order, Plan, Report, Status, Task},
    mirror::{Apply, Mirror, Workspace, check_project},
    prompts::{self, Context, News},
    settings::{Settings, write_atomic},
    tools::Tools,
};

/// Lo que cambia y hay que reflejar en pantalla. Llegan en orden.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Job {
        job: Box<JobInfo>,
    },
    /// Una línea nueva de la conversación, o una que ya estaba y ha cambiado.
    Entry {
        job_id: String,
        entry: Entry,
    },
    Removed {
        job_id: String,
    },
}

/// A quién va un mensaje.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    /// Una propone cómo repartirlo y cada una hace su parte.
    Split,
    /// Las dos hacen lo mismo, para comparar.
    Both,
    Claude,
    Gpt,
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    data: PathBuf,
    /// Se suelta sola al cerrar, también si Unified se cierra de mala manera.
    _lock: std::fs::File,
    sink: Box<dyn Fn(Event) + Send + Sync>,
    state: Mutex<State>,
    /// Un cerrojo por proyecto: las copias se preparan y se juntan de una en una.
    projects: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
}

#[derive(Default)]
struct State {
    settings: Settings,
    tools: Tools,
    jobs: HashMap<String, Job>,
    running: HashMap<(String, Agent), CancellationToken>,
}

impl Engine {
    /// `sink` recibe los eventos. No debe llamar al motor.
    pub fn open(data: PathBuf, sink: impl Fn(Event) + Send + Sync + 'static) -> Result<Self> {
        std::fs::create_dir_all(&data).with_context(|| format!("No se puede crear {}", data.display()))?;
        let data = dunce::canonicalize(data)?;
        let lock = std::fs::File::create(data.join("abierto"))?;
        ensure!(lock.try_lock().is_ok(), "Unified ya está abierto.");
        let settings = Settings::load(&data.join("ajustes.json"))?;
        let state = State { jobs: load_jobs(&data, &settings), settings, ..State::default() };
        Ok(Self {
            inner: Arc::new(Inner {
                data,
                _lock: lock,
                sink: Box::new(sink),
                state: Mutex::new(state),
                projects: Mutex::default(),
            }),
        })
    }

    // --- Consultas -------------------------------------------------------------------

    pub fn settings(&self) -> Settings {
        self.state().settings.clone()
    }

    pub fn tools(&self) -> Tools {
        self.state().tools.clone()
    }

    /// Encargos de un proyecto, del más reciente al más antiguo.
    pub fn jobs(&self, project: &Path) -> Vec<JobInfo> {
        let state = self.state();
        let mut jobs: Vec<_> =
            state.jobs.values().filter(|job| job.info.project == project).map(|j| j.info.clone()).collect();
        jobs.sort_by(|a, b| b.id.cmp(&a.id));
        jobs
    }

    /// Proyectos en los que hay encargos, del más reciente al más antiguo.
    pub fn projects(&self) -> Vec<PathBuf> {
        let state = self.state();
        let mut latest: Vec<_> = state.jobs.values().map(|job| (&job.info.id, &job.info.project)).collect();
        latest.sort_by(|a, b| b.cmp(a));
        let mut projects: Vec<PathBuf> = vec![];
        for (_, project) in latest {
            if !projects.contains(project) && project.is_dir() {
                projects.push(project.clone());
            }
        }
        projects
    }

    pub fn job(&self, id: &str) -> Result<Job> {
        self.state().job(id).cloned()
    }

    pub fn busy(&self) -> bool {
        !self.state().running.is_empty()
    }

    /// Cambios de una IA que aún no están en el proyecto, o los de una entrega anterior.
    pub async fn diff(&self, id: &str, agent: Agent, entry: Option<u64>) -> Result<Vec<FileDiff>> {
        if let Some(entry) = entry {
            let job = self.job(id)?;
            let (from, to) = job.delivery(entry)?;
            return self.with_mirror(&job.info.project, move |mirror| mirror.diff(&from, &to)).await;
        }
        // El usuario puede haber tocado algo en la copia: que vea lo mismo que se va a pasar.
        let at_rest = self.state().check_free(id, &[agent]).is_ok();
        self.with_workspace(id, agent, move |mirror, workspace| {
            let workspace = workspace.as_mut().context("Todavía no hay cambios.")?;
            if at_rest {
                mirror.record(workspace)?;
            }
            mirror.diff(&workspace.base, &workspace.head)
        })
        .await
    }

    // --- Preparativos ----------------------------------------------------------------

    pub fn save_settings(&self, settings: Settings) -> Result<()> {
        settings.save(&self.inner.data.join("ajustes.json"))?;
        self.state().settings = settings;
        Ok(())
    }

    /// Vuelve a mirar qué programas hay instalados y con sesión.
    pub async fn detect_tools(&self) -> Tools {
        let tools = Tools::detect(&self.settings()).await;
        self.state().tools = tools.clone();
        tools
    }

    /// Comprueba una carpeta y la recuerda como proyecto abierto.
    pub fn open_project(&self, project: &Path) -> Result<PathBuf> {
        let project = check_project(project, &self.inner.data)?;
        let mut settings = self.settings();
        settings.last_project = Some(project.clone());
        self.save_settings(settings)?;
        Ok(project)
    }

    // --- Órdenes ---------------------------------------------------------------------

    /// Manda un mensaje. Sin `job`, empieza un encargo nuevo. Devuelve el identificador.
    pub fn send(&self, project: &Path, job: Option<&str>, target: Target, text: &str) -> Result<String> {
        let text = text.trim().to_owned();
        ensure!(!text.is_empty(), "El mensaje está vacío.");
        let agents: &[Agent] = match target {
            Target::Split | Target::Both => &Agent::ALL,
            Target::Claude => &[Agent::Claude],
            Target::Gpt => &[Agent::Gpt],
        };
        let mut state = self.state();
        state.check_installed(agents)?;
        let id = match job {
            Some(id) => {
                state.check_free(id, agents)?;
                id.to_owned()
            }
            None => state.new_job(check_project(project, &self.inner.data)?, &text),
        };

        state.job_mut(&id)?.info.plan = None; // Un mensaje nuevo sustituye al reparto pendiente.
        let lane = (agents.len() == 1).then(|| agents[0]);
        self.push(&mut state, &id, lane, Content::Request { text: text.clone() })?;
        match target {
            Target::Split => {
                let planner = state.settings.planner;
                self.start(&mut state, &id, planner, Order::Plan { request: text })?;
            }
            _ => {
                for agent in agents {
                    let order = Order::Message { text: text.clone(), shared: agents.len() > 1 };
                    self.start(&mut state, &id, *agent, order)?;
                }
            }
        }
        Ok(id)
    }

    /// Da por bueno el reparto, con los cambios que haya hecho el usuario, y empiezan las dos.
    pub fn start_plan(&self, id: &str, tasks: Vec<Task>) -> Result<()> {
        ensure!(!tasks.is_empty(), "El reparto no tiene ninguna tarea.");
        let mut state = self.state();
        state.check_free(id, &Agent::ALL)?;
        let plan =
            state.job_mut(id)?.info.plan.take().context("Este encargo no tiene un reparto pendiente.")?;
        self.start_tasks(&mut state, id, plan.request, tasks)
    }

    pub fn drop_plan(&self, id: &str) -> Result<()> {
        let mut state = self.state();
        state.job_mut(id)?.info.plan = None;
        self.changed(&state, id)
    }

    /// Una revisa lo que ha hecho la otra (`author`).
    pub fn review(&self, id: &str, author: Agent) -> Result<()> {
        let mut state = self.state();
        state.check_installed(&[author.other()])?;
        state.check_free(id, &Agent::ALL)?;
        let job = state.job(id)?;
        let lane = job.info.lane(author);
        ensure!(!lane.changes.is_empty(), "{} no tiene cambios que revisar.", author.name());
        let base = lane.workspace.as_ref().context("No hay copia que revisar.")?.base.clone();
        let request = job.last_request(author);
        self.start(&mut state, id, author.other(), Order::Review { request, base })
    }

    /// Pasa a su autora la última revisión que ha hecho `reviewer`, para que corrija.
    pub fn fix(&self, id: &str, reviewer: Agent) -> Result<()> {
        let author = reviewer.other();
        let mut state = self.state();
        state.check_free(id, &[author])?;
        let job = state.job(id)?;
        let review =
            job.entries.iter().rev().filter(|e| e.lane == Some(reviewer)).find_map(|e| match &e.content {
                Content::Review { text } => Some(text.clone()),
                _ => None,
            });
        let review = review.with_context(|| format!("{} no ha revisado nada todavía.", reviewer.name()))?;
        let text = format!("Corrige lo que ha encontrado {} en su revisión.", reviewer.name());
        self.push(&mut state, id, Some(author), Content::Notice { text })?;
        self.start(&mut state, id, author, Order::Fix { review })
    }

    /// La IA resuelve el choque entre sus cambios y lo que ya hay en el proyecto.
    pub fn resolve(&self, id: &str, agent: Agent) -> Result<()> {
        let mut state = self.state();
        state.check_free(id, &[agent])?;
        let text = "Resuelve el choque con lo que ya hay en el proyecto.".into();
        self.push(&mut state, id, Some(agent), Content::Notice { text })?;
        self.start(&mut state, id, agent, Order::Resolve)
    }

    /// Repite lo último que se le pidió a `agent`, o se lo pasa a la otra.
    pub fn retry(&self, id: &str, agent: Agent, hand_over: bool) -> Result<()> {
        let to = if hand_over { agent.other() } else { agent };
        let mut state = self.state();
        state.check_installed(&[to])?;
        state.check_free(id, &[to])?;
        let order = state.job(id)?.info.lane(agent).order.clone().context("No hay nada que repetir.")?;
        let order = match order {
            order if !hand_over => order,
            Order::Tasks { request, mine, .. } => Order::Tasks { request, mine, theirs: vec![] },
            Order::Message { text, .. } => Order::Message { text, shared: false },
            Order::Plan { request } => Order::Plan { request },
            Order::Review { .. } | Order::Fix { .. } | Order::Resolve => {
                return Err(anyhow!("Esto solo puede hacerlo {}.", agent.name()));
            }
        };
        if hand_over {
            let text = format!("Sigue con lo que no ha podido acabar {}.", agent.name());
            self.push(&mut state, id, Some(to), Content::Notice { text })?;
            state.job_mut(id)?.info.lane_mut(agent).status = Status::Idle;
        }
        self.start(&mut state, id, to, order)
    }

    /// Para a una IA, o a las dos. Lo que lleven hecho se conserva.
    pub fn stop(&self, id: &str, agent: Option<Agent>) {
        for ((job, who), token) in &self.state().running {
            if job == id && agent.is_none_or(|agent| agent == *who) {
                token.cancel();
            }
        }
    }

    // --- Entregas --------------------------------------------------------------------

    /// Lleva los cambios de una IA al proyecto del usuario.
    pub async fn apply(&self, id: &str, agent: Agent) -> Result<Apply> {
        self.state().check_free(id, &[agent])?;
        let (applied, files) = self
            .with_workspace(id, agent, |mirror, workspace| {
                let applied = mirror.apply(workspace.as_mut().context("Todavía no hay cambios.")?)?;
                let files = match &applied {
                    Apply::Done { before, after } => {
                        mirror.diff(before, after).map_or(0, |files| files.len())
                    }
                    _ => 0,
                };
                Ok((applied, files))
            })
            .await?;
        let mut state = self.state();
        if let Apply::Done { before, after } = &applied {
            let (before, after) = (before.clone(), after.clone());
            self.push(&mut state, id, Some(agent), Content::Applied { before, after, files, undone: false })?;
        }
        self.save(state.job(id)?);
        Ok(applied)
    }

    /// Deshace una entrega sin perder lo que haya cambiado después.
    pub async fn undo(&self, id: &str, entry: u64) -> Result<Apply> {
        let job = self.job(id)?;
        let (before, after) = job.delivery(entry)?;
        let undone = self.with_mirror(&job.info.project, move |mirror| mirror.undo(&before, &after)).await?;
        if !matches!(undone, Apply::Conflicts { .. }) {
            let mut state = self.state();
            let job = state.job_mut(id)?;
            if let Some(entry) = job.entries.iter_mut().find(|e| e.id == entry) {
                if let Content::Applied { undone, .. } = &mut entry.content {
                    *undone = true;
                }
                self.emit(Event::Entry { job_id: id.into(), entry: entry.clone() });
            }
            self.save(state.job(id)?);
        }
        Ok(undone)
    }

    /// Descarta los cambios de una IA que no estén en el proyecto.
    pub async fn discard(&self, id: &str, agent: Agent) -> Result<()> {
        self.state().check_free(id, &[agent])?;
        self.with_workspace(id, agent, |mirror, workspace| {
            mirror.discard(workspace.as_mut().context("No hay cambios que descartar.")?)
        })
        .await?;
        let mut state = self.state();
        let lane = state.job_mut(id)?.info.lane_mut(agent);
        (lane.discarded, lane.report) = (true, None);
        let text = "Has descartado sus cambios.".into();
        self.push(&mut state, id, Some(agent), Content::Notice { text })?;
        self.changed(&state, id)?;
        self.save(state.job(id)?);
        Ok(())
    }

    /// Borra un encargo y sus copias. Lo que ya esté en el proyecto se queda.
    pub async fn remove(&self, id: &str) -> Result<()> {
        self.stop(id, None);
        self.wait_until_idle(|state| !state.running.keys().any(|(job, _)| job == id)).await;
        let info = self.job(id)?.info;
        let workspaces: Vec<Workspace> =
            Agent::ALL.iter().filter_map(|agent| info.lane(*agent).workspace.clone()).collect();
        let last = self.jobs(&info.project).len() == 1;
        // Si el proyecto ya no existe no hay espejo que limpiar, pero el encargo se borra igual.
        if info.project.exists() {
            self.with_mirror(&info.project, move |mirror| {
                workspaces.iter().try_for_each(|workspace| mirror.remove(workspace))?;
                if last { mirror.delete() } else { Ok(()) }
            })
            .await?;
        }
        std::fs::remove_dir_all(self.job_dir(id)).or_else(ignore_missing)?;
        self.state().jobs.remove(id);
        self.emit(Event::Removed { job_id: id.into() });
        Ok(())
    }

    /// Para todo antes de cerrar.
    pub async fn shutdown(&self) {
        self.state().running.values().for_each(CancellationToken::cancel);
        self.wait_until_idle(|state| state.running.is_empty()).await;
    }

    async fn wait_until_idle(&self, idle: impl Fn(&State) -> bool) {
        for _ in 0..160 {
            if idle(&self.state()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    // --- El trabajo de cada IA -------------------------------------------------------

    fn start_tasks(&self, state: &mut State, id: &str, request: String, tasks: Vec<Task>) -> Result<()> {
        for agent in Agent::ALL {
            let (mine, theirs): (Vec<_>, Vec<_>) = tasks.iter().cloned().partition(|t| t.agent == agent);
            if mine.is_empty() {
                continue;
            }
            self.push(state, id, Some(agent), Content::Tasks { tasks: mine.clone() })?;
            self.start(state, id, agent, Order::Tasks { request: request.clone(), mine, theirs })?;
        }
        self.changed(state, id)
    }

    /// Apunta que `agent` está trabajando y lo pone a ello en segundo plano.
    fn start(&self, state: &mut State, id: &str, agent: Agent, order: Order) -> Result<()> {
        let lane = state.job_mut(id)?.info.lane_mut(agent);
        lane.status = Status::Working;
        lane.since = now();
        lane.failure = None;
        lane.order = Some(order.clone());
        let stop = CancellationToken::new();
        state.running.insert((id.into(), agent), stop.clone());
        self.changed(state, id)?;
        self.save(state.job(id)?);

        let (engine, id) = (self.clone(), id.to_owned());
        tokio::spawn(async move {
            let result = engine.work(&id, agent, &order, &stop).await;
            engine.finish(&id, agent, order, result).await;
        });
        Ok(())
    }

    async fn work(
        &self,
        id: &str,
        agent: Agent,
        order: &Order,
        stop: &CancellationToken,
    ) -> Result<Finished, Failure> {
        let other_failure = |e: anyhow::Error| Failure::new(FailureKind::Other, format!("{e:#}"));
        let (cwd, conflicts) = self.prepare(id, agent, order).await.map_err(other_failure)?;
        let (run, heard) = {
            let state = self.state();
            let job = state.job(id).map_err(other_failure)?;
            let (lane, tool) = (job.info.lane(agent), state.tools.of(agent));
            let reviewing = matches!(order, Order::Review { .. });
            let news = job.news_for(agent).filter(|_| !reviewing);
            let heard = news.as_ref().map(|(at, _)| *at);
            let context = Context {
                first: lane.session.is_none(),
                discarded: lane.discarded && !reviewing,
                news: news.map(|(_, news)| news),
                conflicts,
            };
            let run = Run {
                agent,
                program: tool.program.clone().unwrap_or_else(|| agent.program().into()),
                path: state.tools.path.clone(),
                cwd,
                prompt: prompts::compose(agent, order, &context, &state.settings),
                access: if order.edits() { Access::Work } else { Access::ReadOnly },
                // La revisión va aparte: mirar con ojos nuevos y sin mezclar conversaciones.
                session: lane.session.clone().filter(|_| !reviewing),
                model: state.settings.of(agent).model.clone().filter(|model| !model.trim().is_empty()),
                schema: matches!(order, Order::Plan { .. }).then(prompts::plan_schema),
            };
            (run, heard)
        };
        let mut log = RunLog { reviewing: matches!(order, Order::Review { .. }), ..RunLog::default() };
        let result = agent::run(&run, stop, &mut |update| self.on_update(id, agent, &mut log, update)).await;
        if let (Ok(_), Ok(job)) = (&result, self.state().job_mut(id)) {
            let lane = job.info.lane_mut(agent);
            lane.heard = heard.unwrap_or(lane.heard);
            lane.discarded &= log.reviewing;
        }
        result
    }

    /// Deja lista la copia en la que va a trabajar, al día con el proyecto. Devuelve la
    /// carpeta y los archivos en los que lo nuevo choca con lo que ya había hecho.
    async fn prepare(&self, id: &str, agent: Agent, order: &Order) -> Result<(PathBuf, Vec<String>)> {
        if let Order::Review { .. } = order {
            return self
                .with_workspace(id, agent.other(), |mirror, workspace| {
                    let workspace = workspace.as_mut().context("No hay copia que revisar.")?;
                    mirror.record(workspace)?;
                    Ok((mirror.cwd(workspace), vec![]))
                })
                .await;
        }
        let (dir, settings) = (self.job_dir(id).join(agent.name().to_lowercase()), self.settings());
        self.with_workspace(id, agent, move |mirror, workspace| {
            let conflicts = match workspace {
                Some(workspace) => mirror.sync(workspace)?,
                None => {
                    *workspace = Some(mirror.create(dir.join(mirror.name()), &settings)?);
                    vec![]
                }
            };
            Ok((workspace.as_ref().map(|w| mirror.cwd(w)).unwrap_or_default(), conflicts))
        })
        .await
    }

    /// Refleja en la conversación lo que va contando la IA.
    fn on_update(&self, id: &str, agent: Agent, log: &mut RunLog, update: Update) {
        let mut state = self.state();
        let known = |key: &str| log.entries.get(key).copied();
        let (key, content) = match update {
            Update::Session(session) => {
                if !log.reviewing
                    && let Ok(job) = state.job_mut(id)
                {
                    job.info.lane_mut(agent).session = Some(session);
                    self.save(job);
                }
                return;
            }
            Update::Message(text) => (None, Content::Message { text }),
            Update::Notice(text) => (None, Content::Notice { text }),
            Update::Retrying(text) => (Some("retry".to_owned()), Content::Notice { text }),
            Update::Action(action) => {
                // El final de una acción solo trae el resultado: lo demás ya se sabía.
                let before = known(&action.key).and_then(|entry| state.job(id).ok()?.action(entry));
                let merged = match before {
                    Some(before) => {
                        // Un bloqueo se avisa antes que su resultado, que llega como fallo.
                        let blocked = before.state == ActionState::Blocked;
                        let state = if blocked { before.state } else { action.state };
                        // De lo que se lee o se edita basta con saber que ha ido bien.
                        let boring = state == ActionState::Done
                            && matches!(before.kind, ActionKind::Read | ActionKind::Edit);
                        Action {
                            label: if action.label.is_empty() { before.label } else { action.label },
                            kind: before.kind,
                            state,
                            output: action.output.or(before.output).filter(|_| !boring),
                            key: action.key,
                        }
                    }
                    None if action.label.is_empty() => return, // De una acción que no se enseña.
                    None => action,
                };
                (Some(merged.key.clone()), Content::Action(merged))
            }
        };
        let existing = key.as_deref().and_then(known);
        let entry = match existing {
            Some(entry) => self.replace(&mut state, id, entry, content),
            None => self.push(&mut state, id, Some(agent), content),
        };
        match (key, entry) {
            (Some(key), Ok(entry)) => drop(log.entries.insert(key, entry)),
            // Cada vez que dice algo se guarda, por si hay un corte.
            (None, Ok(_)) => state.job(id).into_iter().for_each(|job| self.save(job)),
            _ => {}
        }
    }

    async fn finish(&self, id: &str, agent: Agent, order: Order, result: Result<Finished, Failure>) {
        // Lo que haya hecho se guarda aunque se haya parado o haya fallado a medias.
        let mut result = result;
        let mut changed_files = false;
        if order.edits() {
            let recorded = self
                .with_workspace(id, agent, |mirror, workspace| {
                    let Some(workspace) = workspace else { return Ok(false) };
                    let before = workspace.head.clone();
                    mirror.record(workspace)?;
                    Ok(workspace.head != before)
                })
                .await;
            match recorded {
                Ok(changed) => changed_files = changed,
                Err(e) if result.is_ok() => {
                    result = Err(Failure::new(
                        FailureKind::Other,
                        format!("No se han podido guardar sus cambios: {e:#}"),
                    ));
                }
                Err(_) => {}
            }
        }

        let mut state = self.state();
        state.running.remove(&(id.into(), agent));
        let confirm_plan = state.settings.confirm_plan;
        if let Err(e) = self.settle(&mut state, id, agent, &order, result, changed_files, confirm_plan) {
            eprintln!("unified: no se ha podido cerrar el turno de {}: {e:#}", agent.name());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn settle(
        &self,
        state: &mut State,
        id: &str,
        agent: Agent,
        order: &Order,
        result: Result<Finished, Failure>,
        changed_files: bool,
        confirm_plan: bool,
    ) -> Result<()> {
        // Lo que se quedó a medias ya no va a acabar.
        for entry in state.job(id)?.unfinished(agent) {
            let Some(action) = state.job(id)?.action(entry) else { continue };
            self.replace(state, id, entry, Content::Action(Action { state: ActionState::Failed, ..action }))?;
        }
        let mut tasks = None;
        let result = result.and_then(|finished| {
            if let Order::Plan { request } = order {
                let plan = read_plan(&finished, request).ok_or_else(|| {
                    let message = format!("{} no ha devuelto un reparto que se pueda usar.", agent.name());
                    Failure::new(FailureKind::Other, message)
                })?;
                if confirm_plan {
                    state.job_mut(id).map(|job| job.info.plan = Some(plan)).ok();
                } else {
                    tasks = Some(plan);
                }
            }
            Ok(finished)
        });
        match result {
            Ok(finished) => {
                if let Order::Review { .. } = order {
                    let last = state.job(id)?.last_message(agent);
                    let review = Content::Review { text: finished.message.clone() };
                    match last {
                        Some(entry) => self.replace(state, id, entry, review)?,
                        None => self.push(state, id, Some(agent), review)?,
                    };
                }
                let lane = state.job_mut(id)?.info.lane_mut(agent);
                lane.status = Status::Done;
                if order.edits() {
                    lane.report = Some(Report { at: now(), text: finished.message, changed_files });
                }
            }
            Err(failure) => {
                let lane = state.job_mut(id)?.info.lane_mut(agent);
                lane.status = Status::Failed;
                lane.failure = Some(failure.clone());
                self.push(state, id, Some(agent), Content::Failure(failure))?;
            }
        }
        self.changed(state, id)?;
        if let Some(plan) = tasks {
            self.start_tasks(state, id, plan.request, plan.tasks)?;
        }
        self.save(state.job(id)?);
        Ok(())
    }

    // --- Estado, avisos y disco ------------------------------------------------------

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn emit(&self, event: Event) {
        (self.inner.sink)(event);
    }

    fn changed(&self, state: &State, id: &str) -> Result<()> {
        self.emit(Event::Job { job: Box::new(state.job(id)?.info.clone()) });
        Ok(())
    }

    fn push(&self, state: &mut State, id: &str, lane: Option<Agent>, content: Content) -> Result<u64> {
        let entry = state.job_mut(id)?.add(lane, content).clone();
        let number = entry.id;
        self.emit(Event::Entry { job_id: id.into(), entry });
        Ok(number)
    }

    fn replace(&self, state: &mut State, id: &str, entry: u64, content: Content) -> Result<u64> {
        let found =
            state.job_mut(id)?.entries.iter_mut().find(|e| e.id == entry).context("entrada perdida")?;
        found.content = content;
        self.emit(Event::Entry { job_id: id.into(), entry: found.clone() });
        Ok(entry)
    }

    fn job_dir(&self, id: &str) -> PathBuf {
        self.inner.data.join("encargos").join(id)
    }

    fn save(&self, job: &Job) {
        let file = self.job_dir(&job.info.id).join("encargo.json");
        let saved = serde_json::to_vec(job).map_err(Into::into).and_then(|json| write_atomic(&file, &json));
        if let Err(e) = saved {
            eprintln!("unified: no se ha podido guardar el encargo: {e:#}");
        }
    }

    /// Trabaja con las copias de un proyecto, de una en una y sin bloquear lo demás.
    async fn with_mirror<T: Send + 'static>(
        &self,
        project: &Path,
        work: impl FnOnce(&Mirror) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let lock = {
            let mut projects = self.inner.projects.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            projects.entry(project.to_owned()).or_default().clone()
        };
        let _guard = lock.lock().await;
        let (project, data, settings) = (project.to_owned(), self.inner.data.clone(), self.settings());
        tokio::task::spawn_blocking(move || work(&Mirror::open(&project, &data, &settings)?)).await?
    }

    /// Igual, sobre la copia de una IA. Al acabar anota cómo queda y qué cambios tiene.
    async fn with_workspace<T: Send + 'static>(
        &self,
        id: &str,
        agent: Agent,
        work: impl FnOnce(&Mirror, &mut Option<Workspace>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let project = self.job(id)?.info.project;
        let (engine, job) = (self.clone(), id.to_owned());
        self.with_mirror(&project, move |mirror| {
            // Se lee aquí, ya con el turno del proyecto, para no pisar a quien fuera delante.
            let mut workspace = engine.job(&job)?.info.lane(agent).workspace.clone();
            let result = work(mirror, &mut workspace);
            let changes = workspace.as_ref().map(|workspace| changes_in(mirror, workspace));
            let changes = changes.transpose()?.unwrap_or_default();
            let mut state = engine.state();
            let lane = state.job_mut(&job)?.info.lane_mut(agent);
            (lane.workspace, lane.changes) = (workspace, changes);
            engine.changed(&state, &job)?;
            result
        })
        .await
    }
}

/// Qué entrada de la conversación corresponde a cada cosa que hace el programa.
#[derive(Default)]
struct RunLog {
    reviewing: bool,
    entries: HashMap<String, u64>,
}

impl State {
    fn job(&self, id: &str) -> Result<&Job> {
        self.jobs.get(id).context("Ese encargo ya no existe.")
    }

    fn job_mut(&mut self, id: &str) -> Result<&mut Job> {
        self.jobs.get_mut(id).context("Ese encargo ya no existe.")
    }

    fn new_job(&mut self, project: PathBuf, text: &str) -> String {
        let mut number = now();
        while self.jobs.contains_key(&number.to_string()) {
            number += 1;
        }
        let id = number.to_string();
        let (claude, gpt) = (Lane::default(), Lane::default());
        let info = JobInfo { id: id.clone(), project, title: title_of(text), claude, gpt, plan: None };
        self.jobs.insert(id.clone(), Job { info, entries: vec![] });
        id
    }

    fn check_installed(&self, agents: &[Agent]) -> Result<()> {
        if let Some(problem) = &self.tools.git_problem {
            return Err(anyhow!("{problem}"));
        }
        for agent in agents {
            let found = self.tools.of(*agent).program.is_some();
            ensure!(found, "Falta instalar el programa de {} (`{}`).", agent.name(), agent.program());
        }
        Ok(())
    }

    /// Que las IA indicadas estén libres y nadie esté revisando su copia en ese momento.
    fn check_free(&self, id: &str, agents: &[Agent]) -> Result<()> {
        let job = self.job(id)?;
        for agent in agents {
            let busy = |who: Agent| self.running.contains_key(&(id.into(), who));
            ensure!(!busy(*agent), "{} todavía está trabajando en este encargo.", agent.name());
            let reviewer = agent.other();
            let reviewing = matches!(job.info.lane(reviewer).order, Some(Order::Review { .. }));
            ensure!(
                !(busy(reviewer) && reviewing),
                "{} está revisando el trabajo de {}. Espera a que acabe o páralo.",
                reviewer.name(),
                agent.name()
            );
        }
        Ok(())
    }
}

impl Job {
    fn add(&mut self, lane: Option<Agent>, content: Content) -> &Entry {
        let id = self.entries.last().map_or(1, |last| last.id + 1);
        self.entries.push(Entry { id, lane, at: now(), content });
        &self.entries[self.entries.len() - 1]
    }

    /// Lo último que pidió el usuario y que le tocaba a `agent`.
    fn last_request(&self, agent: Agent) -> String {
        let mine = self.entries.iter().rev().filter(|e| e.lane.is_none_or(|lane| lane == agent));
        let request = mine.into_iter().find_map(|entry| match &entry.content {
            Content::Request { text } => Some(text.clone()),
            _ => None,
        });
        request.unwrap_or_else(|| self.info.title.clone())
    }

    fn action(&self, entry: u64) -> Option<Action> {
        self.entries.iter().find(|e| e.id == entry).and_then(|e| match &e.content {
            Content::Action(action) => Some(action.clone()),
            _ => None,
        })
    }

    fn unfinished(&self, agent: Agent) -> Vec<u64> {
        let running = |entry: &&Entry| {
            entry.lane == Some(agent)
                && matches!(&entry.content, Content::Action(a) if a.state == ActionState::Running)
        };
        self.entries.iter().filter(running).map(|entry| entry.id).collect()
    }

    fn last_message(&self, agent: Agent) -> Option<u64> {
        let last = self.entries.iter().rev().find(|entry| entry.lane == Some(agent))?;
        matches!(last.content, Content::Message { .. }).then_some(last.id)
    }

    fn delivery(&self, entry: u64) -> Result<(String, String)> {
        self.entries
            .iter()
            .find(|e| e.id == entry)
            .and_then(|e| match &e.content {
                Content::Applied { before, after, .. } => Some((before.clone(), after.clone())),
                _ => None,
            })
            .context("Esa entrega ya no existe.")
    }

    /// Lo último que ha contado la otra, si `agent` aún no lo sabe.
    fn news_for(&self, agent: Agent) -> Option<(u64, News)> {
        let (me, other) = (self.info.lane(agent), self.info.lane(agent.other()));
        let report = other.report.as_ref().filter(|report| report.at > me.heard)?;
        let delivered = self.entries.iter().any(|entry| {
            entry.lane == Some(agent.other())
                && entry.at >= report.at
                && matches!(entry.content, Content::Applied { undone: false, .. })
        });
        let included = report.changed_files.then_some(delivered && other.changes.is_empty());
        let text: String = report.text.chars().take(3000).collect();
        Some((report.at, News { report: text, included }))
    }
}

fn read_plan(finished: &Finished, request: &str) -> Option<Plan> {
    let mut plan: Plan = match &finished.structured {
        Some(json) => serde_json::from_value(json.clone()).ok()?,
        // Por si contesta con el JSON metido entre texto.
        None => {
            let text = &finished.message;
            serde_json::from_str(text.get(text.find('{')?..=text.rfind('}')?)?).ok()?
        }
    };
    plan.request = request.into();
    (!plan.tasks.is_empty()).then_some(plan)
}

fn title_of(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let mut title: String = line.chars().take(70).collect();
    if title.len() < line.len() {
        title = title.rsplit_once(' ').map_or(title.clone(), |(start, _)| start.to_owned()) + "…";
    }
    title
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

fn ignore_missing(e: std::io::Error) -> std::io::Result<()> {
    if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }
}

/// Cambios de una IA que aún no están en el proyecto.
fn changes_in(mirror: &Mirror, workspace: &Workspace) -> Result<Vec<FileChange>> {
    if workspace.base == workspace.head {
        return Ok(vec![]);
    }
    Ok(mirror.diff(&workspace.base, &workspace.head)?.into_iter().map(|diff| diff.file).collect())
}

/// Lee los encargos guardados. Si Unified se cerró a medias, recoge lo que hubiera hecho cada
/// IA y lo deja dicho.
fn load_jobs(data: &Path, settings: &Settings) -> HashMap<String, Job> {
    let Ok(dirs) = std::fs::read_dir(data.join("encargos")) else { return HashMap::new() };
    dirs.flatten()
        .filter_map(|dir| {
            let text = std::fs::read(dir.path().join("encargo.json")).ok()?;
            let mut job: Job = serde_json::from_slice(&text)
                .inspect_err(|e| eprintln!("unified: no se puede leer {}: {e}", dir.path().display()))
                .ok()?;
            for agent in Agent::ALL {
                for id in job.unfinished(agent) {
                    if let Some(Content::Action(action)) =
                        job.entries.iter_mut().find(|e| e.id == id).map(|e| &mut e.content)
                    {
                        action.state = ActionState::Failed;
                    }
                }
                let project = job.info.project.clone();
                let lane = job.info.lane_mut(agent);
                if lane.status == Status::Working {
                    if let Some(workspace) = &mut lane.workspace {
                        let changes = Mirror::open(&project, data, settings).and_then(|mirror| {
                            mirror.record(workspace)?;
                            changes_in(&mirror, workspace)
                        });
                        match changes {
                            Ok(changes) => lane.changes = changes,
                            Err(e) => eprintln!("unified: no se ha podido recoger lo hecho: {e:#}"),
                        }
                    }
                    let message = "Unified se cerró mientras trabajaba.";
                    let failure = Failure::new(FailureKind::Stopped, message);
                    (lane.status, lane.failure) = (Status::Failed, Some(failure.clone()));
                    job.add(Some(agent), Content::Failure(failure));
                }
            }
            Some((job.info.id.clone(), job))
        })
        .collect()
}
