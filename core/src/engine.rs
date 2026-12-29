//! El motor: recibe órdenes del usuario, pone a trabajar a las IA y avisa de todo.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow, ensure};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::{
    agent::{
        self, Access, Action, ActionKind, ActionState, Agent, Each, Failure, FailureKind, Finished, Run,
        Update, find_json,
    },
    diff::{FileChange, FileDiff},
    disk,
    job::{Content, Delivered, Entry, Job, JobInfo, Order, Plan, Report, Status, Task, upgrade},
    local,
    mirror::{Apply, Mirror, Workspace, check_project},
    models::{self, Known, Models},
    prompts::{self, Context, News},
    settings::Settings,
    tools::{Tool, ToolState, Tools},
};

mod delivery;
mod stages;
pub use delivery::Check;

const NO_PLAN: &str = "Este encargo no tiene un reparto pendiente.";

/// Lo que vale una respuesta sobre los modelos, en milisegundos. Se pregunta cada vez que el
/// usuario vuelve a la ventana, y hay quien va y viene sin parar.
const MOMENT: u64 = 20 * 1000;
const DAY: u64 = 24 * 60 * 60 * 1000;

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
    /// Con qué modelo trabaja una IA y cuáles puede usar.
    Models {
        agent: Agent,
        models: Models,
    },
    /// Se ha sabido algo más de un programa desde [`Engine::detect_tools`].
    Tool {
        agent: Agent,
        tool: Tool,
    },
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
    /// Un cerrojo por repositorio: las copias se preparan y se juntan de una en una, también
    /// si se han abierto varias carpetas suyas.
    projects: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
    /// Cuántas cosas se están haciendo con las copias o escribiendo en los proyectos.
    writing: AtomicUsize,
    /// Lo que no ha ido bien al abrir, para contárselo al usuario.
    warnings: Vec<String>,
    live: crate::live::Pool,
    approval: std::sync::OnceLock<Box<local::Approval>>,
}

#[derive(Default)]
struct State {
    settings: Settings,
    tools: Tools,
    initial_path: Option<std::ffi::OsString>,
    models: Each<Option<Known>>,
    /// A quién se le están preguntando sus modelos, y desde qué carpeta.
    asking: HashMap<Agent, PathBuf>,
    jobs: HashMap<String, Job>,
    checks: HashMap<String, CancellationToken>,
    running: HashMap<(String, Agent), CancellationToken>,
    /// Encargos con una entrega conjunta a medio escribir.
    delivering: HashSet<String>,
}

impl Engine {
    /// `sink` recibe los eventos. No debe llamar al motor ni esperar a nada: hasta que vuelve, el
    /// motor no puede contestar a nadie más.
    pub fn open(data: PathBuf, sink: impl Fn(Event) + Send + Sync + 'static) -> Result<Self> {
        std::fs::create_dir_all(&data).with_context(|| format!("No se puede crear {}", data.display()))?;
        let data = dunce::canonicalize(data)?;
        let _ = disk::make_private(&data); // Hay discos que no tienen permisos.
        let lock = std::fs::File::create(data.join("abierto"))?;
        ensure!(lock.try_lock().is_ok(), "Unified ya está abierto.");
        let (settings, notice) = Settings::load(&data.join("ajustes.json"))?;
        // Si no se puede leer, se vuelve a preguntar y ya está.
        let models = std::fs::read(data.join("modelos.json")).ok();
        let models = models.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        let (jobs, mut warnings) = load_jobs(&data, &settings);
        warnings.splice(0..0, notice);
        let state = State { jobs, settings, models, ..State::default() };
        Ok(Self {
            inner: Arc::new(Inner {
                data,
                _lock: lock,
                sink: Box::new(sink),
                state: Mutex::new(state),
                projects: Mutex::default(),
                writing: AtomicUsize::new(0),
                warnings,
                live: Default::default(),
                approval: Default::default(),
            }),
        })
    }

    // --- Consultas -------------------------------------------------------------------

    pub fn set_command_approval(&self, approve: Box<local::Approval>) {
        let _ = self.inner.approval.set(approve);
    }

    pub fn settings(&self) -> Settings {
        self.state().settings.clone()
    }

    pub fn tools(&self) -> Tools {
        self.state().tools.clone()
    }

    /// Lo que se sabe por ahora. Lo que cambie llega como [`Event::Models`].
    pub fn models(&self) -> Each<Models> {
        let state = self.state();
        Each::new(|agent| models_in(&state.models[agent]))
    }

    pub fn warnings(&self) -> &[String] {
        &self.inner.warnings
    }

    /// Encargos de un proyecto, del más reciente al más antiguo.
    pub fn jobs(&self, project: &Path) -> Vec<JobInfo> {
        let state = self.state();
        let mut jobs: Vec<_> =
            state.jobs.values().filter(|job| job.info.project == project).map(|j| j.info.clone()).collect();
        jobs.sort_by(|a, b| b.id.cmp(&a.id));
        jobs
    }

    /// Proyectos en los que hay encargos, del más reciente al más antiguo. Puede que alguno ya no
    /// esté donde estaba: ver [`Engine::relocate`].
    pub fn projects(&self) -> Vec<PathBuf> {
        let state = self.state();
        let mut latest: Vec<_> = state.jobs.values().map(|job| (&job.info.id, &job.info.project)).collect();
        latest.sort_by(|a, b| b.cmp(a));
        let mut projects: Vec<PathBuf> = vec![];
        for (_, project) in latest {
            if !projects.contains(project) {
                projects.push(project.clone());
            }
        }
        projects
    }

    pub fn job(&self, id: &str) -> Result<Job> {
        self.state().job(id).cloned()
    }

    /// Cuántas IA y pruebas hay en marcha, en el proyecto que sea.
    pub fn working(&self) -> usize {
        let state = self.state();
        state.running.len() + state.checks.len()
    }

    /// Si se está escribiendo en algún proyecto o en alguna copia. No conviene cerrar a medias.
    pub fn writing(&self) -> bool {
        self.inner.writing.load(Ordering::SeqCst) > 0
    }

    pub fn checking(&self) -> bool {
        !self.state().checks.is_empty()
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

    pub fn save_settings(&self, mut settings: Settings) -> Result<()> {
        settings.team = in_order(&settings.team);
        ensure!(!settings.team.is_empty(), "Deja puesta al menos una IA.");
        for agent in settings.team.iter().filter(|a| a.is_local()) {
            let config = &settings.agents[*agent];
            local::worker_url(config.endpoint.as_deref().context("Elige un servidor local.")?)?;
            ensure!(config.model.as_ref().is_some_and(|m| !m.trim().is_empty()), "Elige un modelo local.");
        }
        settings.save(&self.inner.data.join("ajustes.json"))?;
        let mut state = self.state();
        if settings.agents != state.settings.agents || settings.team != state.settings.team {
            self.inner.live.clear();
        }
        state.settings = settings;
        Ok(())
    }

    /// Permite enviar mientras se comprueban versiones y sesiones.
    pub async fn locate_tools(&self) -> Tools {
        let mut tools = Tools::locate(&self.settings()).await;
        let mut state = self.state();
        // La detección completa sustituye esta pista en cuanto termina.
        for agent in [Agent::Claude, Agent::Gpt] {
            tools.agents[agent].version =
                state.models[agent].as_ref().and_then(|known| known.version.clone());
        }
        state.initial_path = Some(tools.path.clone());
        state.tools = tools.clone();
        tools
    }

    /// Vuelve a mirar qué programas hay instalados y con sesión.
    pub async fn detect_tools(&self) -> Tools {
        let initial_path = self.state().initial_path.take();
        let settings = self.settings();
        let mut tools = match initial_path {
            Some(path) => Tools::inspect(&settings, path).await,
            None => Tools::detect(&settings).await,
        };
        let mut state = self.state();
        for agent in state.settings.team.clone() {
            let (tool, before) = (&mut tools.agents[agent], &state.tools.agents[agent]);
            if tool.state == ToolState::Unchecked {
                // Hasta que se le vuelva a preguntar, vale lo último que se supo.
                let known = state.models[agent].as_ref();
                if known.is_some_and(|known| known.version == tool.version) {
                    tool.state = ToolState::Ready;
                } else if before.state == ToolState::LoggedOut && before.program == tool.program {
                    tool.state = ToolState::LoggedOut;
                }
            }
            if tool.state == ToolState::LoggedOut {
                self.know(&mut state, agent, None); // Puede volver a entrar con otra cuenta.
            }
        }
        state.tools = tools.clone();
        tools
    }

    /// Les pregunta con qué modelo trabajan y cuáles tienen. No gasta uso. Lo que contesten va
    /// llegando como [`Event::Models`] y [`Event::Tool`]: algunas tardan unos segundos.
    pub fn ask_models(&self) {
        self.settings().team.into_iter().for_each(|agent| self.ask(agent));
    }

    fn ask(&self, agent: Agent) {
        let Some((run, version)) = self.question(agent) else { return };
        let engine = self.clone();
        tokio::spawn(async move {
            let answer = models::ask(&run).await;
            engine.learn(agent, &run.cwd, version, answer);
        });
    }

    /// Con qué se le pregunta, o nada si no hace falta.
    fn question(&self, agent: Agent) -> Option<(Run, Option<String>)> {
        let mut state = self.state();
        let tool = &state.tools.agents[agent];
        let (program, version) = (tool.program.clone()?, tool.version.clone());
        // De Mistral solo se sabe si ha entrado preguntándoselo.
        if tool.state == ToolState::LoggedOut && agent != Agent::Mistral {
            return None;
        }
        // Menos a Claude y a GPT, hay que abrirles una conversación: con una vez al día basta.
        let lasts = if matches!(agent, Agent::Claude | Agent::Gpt) { MOMENT } else { DAY };
        if let Some(known) = &state.models[agent]
            && known.version == version
            && now().saturating_sub(known.at) < lasts
        {
            return None;
        }
        // Ver [`Engine::open_project`].
        let project = state.settings.last_project.clone().filter(|_| agent == Agent::Claude);
        let cwd = project.filter(|dir| dir.is_dir()).unwrap_or_else(|| self.inner.data.join("modelos"));
        std::fs::create_dir_all(&cwd).ok()?;
        if state.asking.insert(agent, cwd.clone()).is_some_and(|before| before == cwd) {
            return None; // Ya se le está preguntando.
        }
        let run = Run {
            agent,
            program,
            path: state.tools.path.clone(),
            cwd,
            prompt: String::new(),
            access: Access::ReadOnly,
            session: None,
            model: None,
            effort: None,
            schema: None,
        };
        Some((run, version))
    }

    fn learn(&self, agent: Agent, cwd: &Path, version: Option<String>, answer: Result<Models, Failure>) {
        let mut state = self.state();
        if state.asking.get(&agent).is_none_or(|now| now != cwd) {
            return; // Se le ha vuelto a preguntar, desde otro proyecto.
        }
        state.asking.remove(&agent);
        let found = answer.as_ref().err().and_then(state_after).unwrap_or(ToolState::Ready);
        match answer {
            Ok(models) => self.know(&mut state, agent, Some(Known { version, at: now(), models })),
            Err(e) => eprintln!("unified: no se sabe qué modelos tiene {}: {}", agent.name(), e.message),
        }
        self.found(&mut state, agent, found);
    }

    /// Apunta cómo está de verdad un programa, que a veces no se sabe hasta que se usa.
    fn found(&self, state: &mut State, agent: Agent, found: ToolState) {
        if found != ToolState::Ready {
            self.know(state, agent, None);
        }
        let tool = &mut state.tools.agents[agent];
        if tool.program.is_none() || tool.state == found {
            return;
        }
        tool.state = found;
        if found == ToolState::Missing {
            *tool = Tool::default();
        }
        self.emit(Event::Tool { agent, tool: tool.clone() });
    }

    /// Apunta lo que se sabe de los modelos de una, y lo enseña si ha cambiado.
    fn know(&self, state: &mut State, agent: Agent, known: Option<Known>) {
        let models = models_in(&known);
        if models != models_in(&state.models[agent]) {
            self.emit(Event::Models { agent, models });
        }
        state.models[agent] = known;
        let json = serde_json::to_vec(&state.models).map_err(Into::into);
        if let Err(e) = json.and_then(|json| disk::write(&self.inner.data.join("modelos.json"), &json)) {
            eprintln!("unified: no se han podido guardar los modelos: {e:#}");
        }
    }

    /// Comprueba una carpeta y la recuerda como proyecto abierto.
    pub fn open_project(&self, project: &Path) -> Result<PathBuf> {
        let project = check_project(project, &self.inner.data)?;
        let mut settings = self.settings();
        settings.last_project = Some(project.clone());
        self.save_settings(settings)?;
        // Claude Code hace caso también a lo que diga cada proyecto: lo que se sabía ya no vale.
        if let Some(known) = &mut self.state().models.claude {
            known.at = 0;
        }
        self.ask(Agent::Claude);
        Ok(project)
    }

    // --- Órdenes ---------------------------------------------------------------------

    /// Manda un mensaje a `agents`. Sin `job`, empieza un encargo nuevo. Devuelve el identificador.
    /// `split`: una propone cómo repartirlo; si no, todas hacen lo mismo, para comparar.
    pub fn send(
        &self,
        project: &Path,
        job: Option<&str>,
        agents: &[Agent],
        split: bool,
        text: &str,
    ) -> Result<String> {
        let text = text.trim().to_owned();
        ensure!(!text.is_empty(), "El mensaje está vacío.");
        let agents = in_order(agents);
        ensure!(!agents.is_empty(), "Elige quién lo hace.");
        let mut state = self.state();
        state.check_installed(&agents)?;
        let id = match job {
            Some(id) => {
                ensure!(
                    state.job(id)?.info.pipeline.is_none(),
                    "Espera a que acaben las etapas o cancela las pendientes."
                );
                state.check_free(id, &agents)?;
                id.to_owned()
            }
            None => state.new_job(check_project(project, &self.inner.data)?, &text),
        };

        state.job_mut(&id)?.info.plan = None; // Un mensaje nuevo sustituye al reparto pendiente.
        if agents.len() > 1 {
            state.job_mut(&id)?.info.alternatives = !split;
        }
        let lane = (agents.len() == 1).then(|| agents[0]);
        self.push(&mut state, &id, lane, Content::Request { text: text.clone(), to: agents.clone() })?;
        if split && agents.len() > 1 {
            let planner = state.settings.planner_among(&agents);
            self.start(&mut state, &id, planner, Order::Plan { request: text, team: agents, all: false })?;
            return Ok(id);
        }
        for agent in &agents {
            let peers = agents.iter().copied().filter(|peer| peer != agent).collect();
            self.start(&mut state, &id, *agent, Order::Message { text: text.clone(), peers })?;
        }
        Ok(id)
    }

    /// Da por bueno el reparto, con los cambios que haya hecho el usuario, y empiezan.
    pub fn start_plan(&self, id: &str, tasks: Vec<Task>) -> Result<()> {
        ensure!(!tasks.is_empty(), "El reparto no tiene ninguna tarea.");
        let agents: Vec<_> = tasks.iter().map(|task| task.agent).collect();
        let mut state = self.state();
        state.check_installed(&agents)?;
        state.check_free(id, &agents)?;
        stages::validate(&tasks)?;
        let plan = state.job_mut(id)?.info.plan.take().context(NO_PLAN)?;
        self.start_tasks(&mut state, id, plan.request, tasks)
    }

    /// Bastaba con menos, pero el usuario quiere que trabajen todas las que eligió.
    pub fn use_all(&self, id: &str) -> Result<()> {
        let mut state = self.state();
        let plan = state.job(id)?.info.plan.clone().context(NO_PLAN)?;
        let planner = state.settings.planner_among(&plan.team);
        state.check_installed(&plan.team)?;
        state.check_free(id, &[planner])?;
        state.job_mut(id)?.info.plan = None;
        let order = Order::Plan { request: plan.request, team: plan.team, all: true };
        self.start(&mut state, id, planner, order)
    }

    pub fn drop_plan(&self, id: &str) -> Result<()> {
        let mut state = self.state();
        state.job_mut(id)?.info.plan = None;
        self.save(state.job(id)?);
        self.changed(&state, id)
    }

    /// `reviewer` revisa lo que ha hecho `author`.
    pub fn review(&self, id: &str, author: Agent, reviewer: Agent) -> Result<()> {
        ensure!(author != reviewer, "Es mejor que lo revise otra.");
        let mut state = self.state();
        state.check_installed(&[reviewer])?;
        state.check_idle(id, &[author, reviewer])?;
        let job = state.job(id)?;
        let lane = &job.info.lanes[author];
        ensure!(!lane.changes.is_empty(), "{} no tiene cambios que revisar.", author.name());
        let base = lane.workspace.as_ref().context("No hay copia que revisar.")?.base.clone();
        let request = job.last_request(author);
        self.start(&mut state, id, reviewer, Order::Review { request, base, author })
    }

    /// Pasa a su autora la revisión `entry`, para que corrija.
    pub fn fix(&self, id: &str, entry: u64) -> Result<()> {
        let mut state = self.state();
        let selected = state.job(id)?.entries.iter().find(|e| e.id == entry).cloned();
        let Some(Entry {
            lane: Some(reviewer),
            reviewed: head,
            content: Content::Review { text: review, author },
            ..
        }) = selected
        else {
            return Err(anyhow!("Esa revisión ya no existe."));
        };
        state.check_free(id, &[author])?;
        let job = state.job(id)?;
        let lane = &job.info.lanes[author];
        ensure!(
            !lane.changes.is_empty()
                && head.is_some()
                && head.as_ref() == lane.workspace.as_ref().map(|w| &w.head),
            "La revisión ya no corresponde a la copia. Vuelve a revisarla."
        );
        let text = format!("Corrige lo que ha encontrado {} en su revisión.", reviewer.name());
        self.push(&mut state, id, Some(author), Content::Notice { text })?;
        self.start(&mut state, id, author, Order::Fix { review, reviewer, head })
    }

    /// La IA resuelve el choque entre sus cambios y lo que ya hay en el proyecto.
    pub fn resolve(&self, id: &str, agent: Agent) -> Result<()> {
        let mut state = self.state();
        state.check_free(id, &[agent])?;
        let text = "Resuelve el choque con lo que ya hay en el proyecto.".into();
        self.push(&mut state, id, Some(agent), Content::Notice { text })?;
        self.start(&mut state, id, agent, Order::Resolve)
    }

    /// Repite lo último que se le pidió a `agent`, o se lo pasa a `to`.
    pub fn retry(&self, id: &str, agent: Agent, to: Option<Agent>) -> Result<()> {
        let mut state = self.state();
        self.retry_locked(&mut state, id, agent, to, None)
    }

    fn retry_locked(
        &self,
        state: &mut State,
        id: &str,
        agent: Agent,
        to: Option<Agent>,
        inherited: Option<String>,
    ) -> Result<()> {
        let to = to.unwrap_or(agent);
        state.check_idle(id, &[agent])?;
        ensure!(
            to == agent || state.job(id)?.info.pipeline.is_none(),
            "Cancela las etapas pendientes antes del relevo."
        );
        state.check_installed(&[to])?;
        state.check_free(id, &[to])?;
        let lane = &state.job(id)?.info.lanes[agent];
        let order = lane.order.clone().context("No hay nada que repetir.")?;
        if to == agent {
            if let Order::Review { author, .. } = &order {
                state.check_idle(id, &[*author])?;
            }
            return self.start(state, id, to, order);
        }
        ensure!(!order.final_review(), "Reintenta la revisión final con la misma IA.");
        // Sin uso o sin sesión no va a poder con nada: que no cuenten con ella.
        let out = lane.failure.as_ref().is_some_and(|failure| {
            use FailureKind::{LoggedOut, NotInstalled, UsageLimit};
            matches!(failure.kind, NotInstalled | LoggedOut | UsageLimit)
        });
        let order = match order {
            Order::Tasks { request, mine, mut theirs } => {
                theirs.retain(|task| task.agent != to);
                Order::Tasks { request, mine, theirs }
            }
            Order::Message { text, .. } => Order::Message { text, peers: vec![] },
            Order::Plan { request, mut team, all } => {
                team.retain(|one| *one != agent || !out);
                team.push(to);
                match in_order(&team) {
                    one if one.len() == 1 => Order::Message { text: request, peers: vec![] },
                    team => Order::Plan { request, team, all },
                }
            }
            Order::Review { .. } | Order::Fix { .. } | Order::Resolve => {
                return Err(anyhow!("Esto solo puede hacerlo {}.", agent.name()));
            }
        };
        let order = match (order, inherited) {
            (Order::Message { text, peers }, Some(context)) => {
                Order::Message { text: format!("{context}\n\n{text}"), peers }
            }
            (Order::Tasks { request, mine, theirs }, Some(context)) => {
                Order::Tasks { request: format!("{context}\n\n{request}"), mine, theirs }
            }
            (order, _) => order,
        };
        let text = format!("Sigue con lo que no ha podido acabar {}.", agent.name());
        self.push(state, id, Some(to), Content::Notice { text })?;
        state.job_mut(id)?.info.lanes[agent].status = Status::Idle;
        self.start(state, id, to, order)
    }

    /// Para a una IA, o a todas. Lo que lleven hecho se conserva.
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
        let (applied, files, base, head) = self
            .with_workspace(id, agent, |mirror, workspace| {
                let workspace = workspace.as_mut().context("Todavía no hay cambios.")?;
                mirror.record(workspace)?;
                let (base, head) = (workspace.base.clone(), workspace.head.clone());
                let applied = mirror.apply(workspace)?;
                let files = match &applied {
                    Apply::Done { before, after } => {
                        mirror.diff(before, after).map_or(0, |files| files.len())
                    }
                    _ => 0,
                };
                Ok((applied, files, base, head))
            })
            .await?;
        let mut state = self.state();
        let mut inputs = vec![];
        if !matches!(applied, Apply::Conflicts { .. }) {
            inputs = std::mem::take(&mut state.job_mut(id)?.info.lanes[agent].inputs);
            self.changed(&state, id)?;
        }
        if let Apply::Done { before, after } = &applied {
            let (before, after) = (before.clone(), after.clone());
            self.push(&mut state, id, Some(agent), Content::Applied { before, after, files, undone: false })?;
            let entry = state.job_mut(id)?.entries.last_mut().context("Falta la entrega.")?;
            entry.delivered = vec![Delivered { agent, base, head, inputs }];
        }
        self.save(state.job(id)?);
        Ok(applied)
    }

    /// Deshace una entrega sin perder lo que haya cambiado después. El trabajo vuelve a quedar
    /// pendiente en la copia de cada una, por si el usuario se arrepiente.
    pub async fn undo(&self, id: &str, entry: u64) -> Result<Apply> {
        let job = self.job(id)?;
        let (before, after) = job.delivery(entry)?;
        let found = job.entries.iter().find(|e| e.id == entry).context("Esa entrega ya no existe.")?;
        ensure!(
            !matches!(found.content, Content::Applied { undone: true, .. }),
            "Esa entrega ya está deshecha."
        );
        let (engine, job_id, delivered) = (self.clone(), id.to_owned(), found.delivered.clone());
        let undone = self
            .with_mirror(&job.info.project, move |mirror| {
                let undone = mirror.undo(&before, &after)?;
                if !matches!(undone, Apply::Conflicts { .. })
                    && let Err(e) = engine.give_back(mirror, &job_id, &delivered)
                {
                    eprintln!("unified: no se ha podido devolver el trabajo a su copia: {e:#}");
                }
                Ok(undone)
            })
            .await?;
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

    /// Devuelve a cada una, como pendiente, el trabajo de una entrega que se ha deshecho.
    fn give_back(&self, mirror: &Mirror, id: &str, delivered: &[Delivered]) -> Result<()> {
        let mut renewed = HashMap::new();
        for work in delivered {
            let agent = work.agent;
            // Si está trabajando, su copia no se puede tocar.
            let copy = {
                let state = self.state();
                let free = state.check_free(id, &[agent]).is_ok();
                state.job(id)?.info.lanes[agent].workspace.clone().filter(|_| free)
            };
            let Some(mut copy) = copy else { continue };
            let restored = mirror.restore(&mut copy, &work.base, &work.head)?;
            let changes = changes_in(mirror, &copy)?;
            let mut state = self.state();
            let lane = &mut state.job_mut(id)?.info.lanes[agent];
            if restored {
                renewed.insert(work.head.clone(), copy.head.clone());
                lane.inputs = work.inputs.clone();
                lane.discarded = false;
            }
            (lane.workspace, lane.changes) = (Some(copy), changes);
        }
        let mut state = self.state();
        for work in delivered {
            for (_, version) in &mut state.job_mut(id)?.info.lanes[work.agent].inputs {
                if let Some(now) = renewed.get(version) {
                    version.clone_from(now);
                }
            }
        }
        self.changed(&state, id)
    }

    /// Descarta los cambios de una IA que no estén en el proyecto.
    pub async fn discard(&self, id: &str, agent: Agent) -> Result<()> {
        self.state().check_free(id, &[agent])?;
        self.with_workspace(id, agent, |mirror, workspace| {
            mirror.discard(workspace.as_mut().context("No hay cambios que descartar.")?)
        })
        .await?;
        let mut state = self.state();
        let lane = &mut state.job_mut(id)?.info.lanes[agent];
        lane.inputs.clear();
        (lane.discarded, lane.report) = (true, None);
        let text = "Has descartado sus cambios.".into();
        self.push(&mut state, id, Some(agent), Content::Notice { text })?;
        self.changed(&state, id)?;
        self.save(state.job(id)?);
        Ok(())
    }

    /// Borra un encargo y sus copias. Lo que ya esté en el proyecto se queda.
    pub async fn remove(&self, id: &str) -> Result<()> {
        self.cancel_stages(id)?;
        self.stop_check(id);
        self.stop(id, None);
        self.wait_until_idle(|state| {
            !state.checks.contains_key(id) && !state.running.keys().any(|(job, _)| job == id)
        })
        .await;
        self.inner.live.remove(id);
        let info = self.job(id)?.info;
        let workspaces: Vec<Workspace> =
            info.lanes.iter().filter_map(|(_, lane)| lane.workspace.clone()).collect();
        let others: Vec<PathBuf> = {
            let state = self.state();
            let others = state.jobs.values().filter(|job| job.info.id != id);
            others.map(|job| job.info.project.clone()).collect()
        };
        // Si el proyecto ya no existe no hay espejo que limpiar, pero el encargo se borra igual.
        if info.project.exists() {
            self.with_mirror(&info.project, move |mirror| {
                workspaces.iter().try_for_each(|workspace| mirror.remove(workspace))?;
                // El espejo es de todo el repositorio: puede haber encargos en otra carpeta suya.
                let used = others.iter().any(|project| project.starts_with(mirror.root()));
                if used { Ok(()) } else { mirror.delete() }
            })
            .await?;
        }
        disk::remove_dir(&self.job_dir(id))?;
        self.state().jobs.remove(id);
        self.emit(Event::Removed { job_id: id.into() });
        Ok(())
    }

    /// Cambia el título de un encargo.
    pub fn rename(&self, id: &str, title: &str) -> Result<()> {
        let title = title_of(title.trim());
        ensure!(!title.is_empty(), "El título está vacío.");
        let mut state = self.state();
        state.job_mut(id)?.info.title = title;
        self.save(state.job(id)?);
        self.changed(&state, id)
    }

    /// El usuario ha movido un proyecto: sus encargos lo siguen a la carpeta nueva.
    pub async fn relocate(&self, from: &Path, to: &Path) -> Result<PathBuf> {
        ensure!(!from.is_dir(), "{} sigue en su sitio.", from.display());
        let to = check_project(to, &self.inner.data)?;
        let (engine, from, target) = (self.clone(), from.to_owned(), to.clone());
        tokio::task::spawn_blocking(move || engine.relocate_now(&from, &target)).await??;
        Ok(to)
    }

    fn relocate_now(&self, from: &Path, to: &Path) -> Result<()> {
        let mirror = Mirror::locate(to, &self.inner.data)?;
        // Si es una carpeta de un repositorio, se ha movido el repositorio entero.
        let depth = to.strip_prefix(mirror.root()).map_or(0, |inside| inside.components().count());
        let old_root = from.ancestors().nth(depth).unwrap_or(from).to_owned();
        let moved = |project: &Path| Some(mirror.root().join(project.strip_prefix(&old_root).ok()?));
        let mut state = self.state();
        let ids: Vec<String> = state
            .jobs
            .values()
            .filter(|job| job.info.project.starts_with(&old_root))
            .map(|job| job.info.id.clone())
            .collect();
        for id in &ids {
            let agents: Vec<Agent> = state.job(id)?.info.lanes.iter().map(|(agent, _)| agent).collect();
            state.check_idle(id, &agents)?;
        }
        let copies: Vec<Workspace> = ids
            .iter()
            .flat_map(|id| state.jobs[id].info.lanes.iter().filter_map(|(_, lane)| lane.workspace.clone()))
            .collect();
        mirror.adopt(&copies, &state.settings)?;
        for id in &ids {
            let job = state.job_mut(id)?;
            if let Some(project) = moved(&job.info.project) {
                job.info.project = project;
            }
            self.save(state.job(id)?);
        }
        let mut settings = state.settings.clone();
        settings.profiles =
            settings.profiles.into_iter().map(|(path, p)| (moved(&path).unwrap_or(path), p)).collect();
        settings.last_project = Some(to.to_owned());
        settings.save(&self.inner.data.join("ajustes.json"))?;
        state.settings = settings;
        Ok(())
    }

    /// Para todo antes de cerrar.
    pub async fn shutdown(&self) {
        {
            let mut state = self.state();
            for job in state.jobs.values_mut() {
                job.info.pipeline = None;
            }
            state.running.values().chain(state.checks.values()).for_each(CancellationToken::cancel);
        }
        self.wait_until_idle(|state| state.running.is_empty() && state.checks.is_empty()).await;
        // A lo que se está escribiendo se le da más tiempo: cortarlo dejaría el proyecto a medias.
        for _ in 0..10 {
            self.wait_until_idle(|_| !self.writing()).await;
        }
        self.inner.live.clear();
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
        let current = tasks.iter().map(|t| t.stage).min().context(NO_PLAN)?;
        if tasks.iter().any(|t| t.stage != current) {
            state.job_mut(id)?.info.pipeline =
                Some(crate::job::Pipeline { request: request.clone(), tasks: tasks.clone(), current });
        }
        self.launch_stage(state, id, request, tasks, current)
    }

    fn launch_stage(
        &self,
        state: &mut State,
        id: &str,
        request: String,
        tasks: Vec<Task>,
        current: u8,
    ) -> Result<()> {
        for agent in tasks.iter().map(|t| t.agent).collect::<std::collections::BTreeSet<_>>() {
            if !tasks.iter().any(|t| t.agent == agent && t.stage == current) {
                continue;
            }
            let (mine, theirs): (Vec<_>, Vec<_>) = tasks.iter().cloned().partition(|t| t.agent == agent);
            if mine.is_empty() {
                continue;
            }
            // Una sola tarea sin más detalles es el encargo tal cual.
            if tasks.len() == 1 && mine[0].instructions.trim().is_empty() {
                self.push(
                    state,
                    id,
                    Some(agent),
                    Content::Notice { text: "Le toca el encargo entero.".into() },
                )?;
                self.start(state, id, agent, Order::Message { text: request.clone(), peers: vec![] })?;
                continue;
            }
            self.push(state, id, Some(agent), Content::Tasks { tasks: mine.clone() })?;
            self.start(state, id, agent, Order::Tasks { request: request.clone(), mine, theirs })?;
        }
        self.changed(state, id)
    }

    /// Apunta que `agent` está trabajando y lo pone a ello en segundo plano.
    fn start(&self, state: &mut State, id: &str, agent: Agent, order: Order) -> Result<()> {
        let chosen = &state.settings.agents[agent];
        let endpoint = chosen.endpoint.clone();
        let (model, effort) = (chosen.model.clone(), chosen.effort.clone());
        let lane = &mut state.job_mut(id)?.info.lanes[agent];
        (lane.model, lane.effort) = (model, effort);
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
            let turn = engine.clone().turn(id.clone(), agent, order.clone(), stop, endpoint);
            let turn = tokio::spawn(turn);
            if let Err(e) = turn.await {
                // Un fallo de Unified no puede dejarla «trabajando» para siempre.
                eprintln!("unified: el turno de {} se ha roto: {e}", agent.name());
                let failure = Failure::new(
                    FailureKind::Other,
                    "Unified ha tenido un fallo interno en este turno. Lo que llevara hecho sigue en su copia.",
                );
                let mut state = engine.state();
                state.running.remove(&(id.clone(), agent));
                if let Err(e) = engine.settle(&mut state, &id, agent, &order, Err(failure), false) {
                    eprintln!("unified: no se ha podido cerrar el turno de {}: {e:#}", agent.name());
                }
            }
        });
        Ok(())
    }

    async fn turn(
        self,
        id: String,
        agent: Agent,
        order: Order,
        stop: CancellationToken,
        endpoint: Option<String>,
    ) {
        if let Some(plan) = self.advise(&id, agent, &order, &stop).await {
            let mut state = self.state();
            state.running.remove(&(id.clone(), agent));
            // Al final no ha hecho falta que hiciera nada.
            state.job_mut(&id).map(|job| job.info.lanes[agent].status = Status::Idle).ok();
            if let Err(e) = self.accept(&mut state, &id, plan) {
                eprintln!("unified: no se ha podido proponer el reparto: {e:#}");
            }
            return;
        }
        let result = self.work(&id, agent, &order, &stop, endpoint.as_deref()).await;
        self.finish(&id, agent, order, result).await;
    }

    /// Antes de gastar uso de ninguna cuenta, pregunta a la IA local si merece la pena repartirlo.
    /// Si basta con una, el reparto ya está hecho.
    async fn advise(&self, id: &str, agent: Agent, order: &Order, stop: &CancellationToken) -> Option<Plan> {
        let Order::Plan { request, team, all: false } = order else { return None };
        let settings = self.settings();
        let local = settings.local.as_ref()?;
        let project = self.job(id).ok()?.info.project;
        let say = |text: &str| Content::Notice { text: text.into() };
        let asking = say("Preguntando a tu IA local si merece la pena repartirlo.");
        let entry = self.push(&mut self.state(), id, Some(agent), asking).ok()?;

        let ask = async {
            let files = self.with_mirror(&project, Mirror::files).await?;
            local::advise(local, request, team, &files, &settings).await
        };
        let advice = tokio::select! {
            _ = stop.cancelled() => return None,
            advice = ask => advice,
        };
        let (text, plan) = match advice {
            Ok(advice) if advice.split => {
                (format!("Tu IA local ve trabajo para varias: {}", advice.why), None)
            }
            Ok(advice) => {
                let title = prompts::WHOLE.into();
                let tasks = vec![Task { stage: 1, agent: advice.who, title, instructions: String::new() }];
                let (request, team) = (request.clone(), team.clone());
                let plan = Plan { summary: advice.why, tasks, request, team, by: None };
                (format!("Tu IA local cree que basta con {}.", advice.who.name()), Some(plan))
            }
            Err(e) => (format!("Tu IA local {e:#}: lo decide {}.", agent.name()), None),
        };
        self.replace(&mut self.state(), id, entry, say(&text)).ok()?;
        plan
    }

    /// Deja un reparto a la espera del visto bueno, o lo pone en marcha si no hay que enseñarlo antes.
    fn accept(&self, state: &mut State, id: &str, plan: Plan) -> Result<()> {
        let agents: Vec<_> = plan.tasks.iter().map(|task| task.agent).collect();
        // Mientras se preparaba, el usuario le puede haber pedido otra cosa a alguna.
        if state.settings.confirm_plan
            || stages::validate(&plan.tasks).is_err()
            || state.check_free(id, &agents).is_err()
        {
            state.job_mut(id)?.info.plan = Some(plan);
        } else {
            // Sin la barra en la que verlo, que quede dicho por qué se reparte así.
            self.push(state, id, None, Content::Notice { text: plan.summary })?;
            self.start_tasks(state, id, plan.request, plan.tasks)?;
        }
        self.changed(state, id)?;
        self.save(state.job(id)?);
        Ok(())
    }

    async fn work(
        &self,
        id: &str,
        agent: Agent,
        order: &Order,
        stop: &CancellationToken,
        endpoint: Option<&str>,
    ) -> Result<Finished, Failure> {
        if stop.is_cancelled() {
            return Err(Failure::stopped());
        }
        let other_failure = |e: anyhow::Error| Failure::new(FailureKind::Other, format!("{e:#}"));
        let trace = std::env::var_os("UNIFIED_TIMINGS").is_some();
        let started = std::time::Instant::now();
        let (cwd, conflicts, _temporary) = self.prepare(id, agent, order).await.map_err(other_failure)?;
        let mut log = RunLog {
            reviewing: matches!(order, Order::Review { .. }) || order.final_review(),
            ..RunLog::default()
        };
        loop {
            let (run, heard) = self.brief(id, agent, order, &cwd, &conflicts).map_err(other_failure)?;
            let prepared = started.elapsed();
            let mut first = None;
            let mut report = |update| {
                if matches!(update, Update::Preview(_) | Update::Message(_) | Update::Action(_)) {
                    first.get_or_insert_with(|| started.elapsed());
                }
                self.on_update(id, agent, &mut log, update)
            };
            let result = if agent.is_local() {
                let endpoint = endpoint.context("Falta el servidor local").map_err(other_failure)?;
                tokio::select! {
                    biased;
                    _ = stop.cancelled()=>Err(Failure::stopped()),
                    answer=local::work(&run,endpoint,self.inner.approval.get().map(Box::as_ref),&mut report)=>answer.map_err(other_failure),
                }
            } else {
                let version = self.state().tools.agents[agent].version.clone();
                if crate::live::supported(&run, version.as_deref()) {
                    let models = models_in(&self.state().models[agent]);
                    self.inner.live.run(id, &run, &models, stop, &mut report).await
                } else {
                    agent::run(&run, stop, &mut report).await
                }
            };
            if trace {
                eprintln!(
                    "unified {agent:?}: preparación {prepared:?}, primera actividad {first:?}, total {:?}",
                    started.elapsed()
                );
            }
            let mut state = self.state();
            let Ok(job) = state.job_mut(id) else { return result };
            let lane = &mut job.info.lanes[agent];
            match &result {
                Ok(_) => {
                    lane.heard = heard.max(lane.heard);
                    lane.discarded &= log.reviewing;
                }
                // Los programas borran las conversaciones viejas. Se le vuelve a contar todo.
                Err(failure) if failure.kind == FailureKind::Forgotten && run.session.is_some() => {
                    (lane.session, lane.heard) = (None, 0);
                    let text = format!("{} ya no recuerda esta conversación: empieza otra.", agent.name());
                    let _ = self.push(&mut state, id, Some(agent), Content::Notice { text });
                    continue;
                }
                Err(_) => {}
            }
            return result;
        }
    }

    /// Lo que hay que decirle, y hasta cuándo va a quedar al corriente de lo de las demás.
    fn brief(
        &self,
        id: &str,
        agent: Agent,
        order: &Order,
        cwd: &Path,
        conflicts: &[String],
    ) -> Result<(Run, u64)> {
        let state = self.state();
        let job = state.job(id)?;
        let (lane, tool) = (&job.info.lanes[agent], &state.tools.agents[agent]);
        let reviewing = matches!(order, Order::Review { .. }) || order.final_review();
        let (heard, news) = if reviewing { (0, vec![]) } else { job.news_for(agent) };
        let mut news = news;
        for update in &mut news {
            if lane.inputs.iter().any(|(who, _)| *who == update.who) {
                update.included = Some(true);
            }
        }
        let context = Context {
            first: !agent.is_local() && lane.session.is_none(),
            discarded: lane.discarded && !reviewing,
            news,
            conflicts: conflicts.to_vec(),
        };
        // La revisión va aparte: mirar con ojos nuevos y sin mezclar conversaciones.
        let session = lane.session.clone().filter(|_| !reviewing);
        let models = models_in(&state.models[agent]);
        let (model, effort) = models.pick(lane.model.as_deref(), lane.effort.as_deref(), session.is_some());
        let mut prompt = prompts::compose(order, &context, &state.settings);
        if agent.is_local() && !reviewing {
            let history = job
                .entries
                .iter()
                .rev()
                .filter_map(|entry| match &entry.content {
                    Content::Request { text, to } if to.contains(&agent) => Some(("usuario", text)),
                    Content::Message { text } if entry.lane == Some(agent) => Some(("asistente", text)),
                    _ => None,
                })
                .skip_while(|(role, _)| *role == "usuario")
                .take(6)
                .map(|(role, text)| format!("{role}: {}", text.chars().take(1000).collect::<String>()))
                .collect::<Vec<_>>();
            if !history.is_empty() {
                prompt = format!(
                    "Conversación reciente:\n{}\nPetición actual:\n{prompt}",
                    history.into_iter().rev().collect::<Vec<_>>().join("\n")
                );
            }
        }
        let run = Run {
            agent,
            program: tool.program.clone().unwrap_or_else(|| agent.program().into()),
            path: state.tools.path.clone(),
            cwd: cwd.to_owned(),
            prompt,
            access: if order.edits() { Access::Work } else { Access::ReadOnly },
            session,
            model,
            effort,
            schema: match order {
                Order::Plan { team, .. } => Some(prompts::plan_schema(team)),
                _ => None,
            },
        };
        Ok((run, heard))
    }

    /// Deja lista la copia en la que va a trabajar, al día con el proyecto. Devuelve la
    /// carpeta y los archivos en los que lo nuevo choca con lo que ya había hecho.
    async fn prepare(
        &self,
        id: &str,
        agent: Agent,
        order: &Order,
    ) -> Result<(PathBuf, Vec<String>, Option<tempfile::TempDir>)> {
        if let Order::Review { author, .. } = order {
            let (cwd, head) = self
                .with_workspace(id, *author, |mirror, workspace| {
                    let workspace = workspace.as_mut().context("No hay copia que revisar.")?;
                    mirror.record(workspace)?;
                    Ok((mirror.cwd(workspace), workspace.head.clone()))
                })
                .await?;
            self.state().job_mut(id)?.info.lanes[agent].review_head = Some(head);
            return Ok((cwd, vec![], None));
        }
        if let Order::Tasks { mine, theirs, .. } = order
            && let Some(task) = mine.first()
            && theirs.iter().any(|t| t.stage < task.stage)
        {
            return self.prepare_stage(id, agent, task.stage, theirs).await;
        }
        let expected = match order {
            Order::Fix { head, .. } => Some(head.clone().context("Hay que volver a revisar esta copia.")?),
            _ => None,
        };
        let (dir, settings) = (self.job_dir(id).join(agent.id()), self.settings());
        self.with_workspace(id, agent, move |mirror, workspace| {
            let conflicts = match workspace {
                Some(workspace) => {
                    if let Some(head) = &expected {
                        mirror.record(workspace)?;
                        ensure!(workspace.head == *head, "La copia cambió. Vuelve a revisarla.");
                    }
                    let conflicts = mirror.sync(workspace)?;
                    if let Some(head) = &expected {
                        ensure!(
                            mirror.diff(head, &workspace.head)?.is_empty(),
                            "El proyecto cambió desde la revisión. Vuelve a revisarlo."
                        );
                    }
                    conflicts
                }
                None => {
                    *workspace = Some(mirror.create(dir.join(mirror.name()), &settings)?);
                    vec![]
                }
            };
            Ok((workspace.as_ref().map(|w| mirror.cwd(w)).unwrap_or_default(), conflicts, None))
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
                    && job.info.lanes[agent].session.as_ref() != Some(&session)
                {
                    job.info.lanes[agent].session = Some(session);
                    self.save(job);
                }
                return;
            }
            Update::Own(model, level) => {
                if let Some(mut known) = state.models[agent].clone() {
                    known.models.set_own(model, level);
                    self.know(&mut state, agent, Some(known));
                }
                return;
            }
            Update::Preview(text) => {
                let content = Content::Message { text };
                if let Some(entry) = log.preview {
                    let _ = self.replace(&mut state, id, entry, content);
                } else {
                    log.preview = self.push(&mut state, id, Some(agent), content).ok();
                }
                return;
            }
            Update::Message(text) => {
                if let Some(entry) = log.preview.take() {
                    let _ = self.replace(&mut state, id, entry, Content::Message { text });
                    if let Ok(job) = state.job(id) {
                        self.save(job);
                    }
                    return;
                }
                (None, Content::Message { text })
            }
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
                        let same = action.label.is_empty();
                        Action {
                            kind: if same { before.kind } else { action.kind },
                            label: if same { before.label } else { action.label },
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
            (None, Ok(_)) => state.job(id).into_iter().for_each(|job| self.save_as(job, disk::write_soon)),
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
        if let Some(found) = result.as_ref().err().and_then(state_after) {
            self.found(&mut state, agent, found);
        }
        // Puede que ya no tenga el modelo que se le ha pedido.
        let doubt = matches!(&result, Err(failure) if failure.kind == FailureKind::Other);
        if let (true, Some(known)) = (doubt, &mut state.models[agent]) {
            known.at = 0;
        }
        if let Err(e) = self.settle(&mut state, id, agent, &order, result, changed_files) {
            eprintln!("unified: no se ha podido cerrar el turno de {}: {e:#}", agent.name());
        }
        drop(state);
        if doubt {
            self.ask(agent);
        }
    }

    fn settle(
        &self,
        state: &mut State,
        id: &str,
        agent: Agent,
        order: &Order,
        result: Result<Finished, Failure>,
        changed_files: bool,
    ) -> Result<()> {
        // Lo que se quedó a medias ya no va a acabar.
        for entry in state.job(id)?.unfinished(agent) {
            let Some(action) = state.job(id)?.action(entry) else { continue };
            self.replace(state, id, entry, Content::Action(Action { state: ActionState::Failed, ..action }))?;
        }
        let result = result.and_then(|finished| {
            let Order::Plan { request, team, .. } = order else { return Ok((finished, None)) };
            let plan = read_plan(&finished, request, team).ok_or_else(|| {
                let message = format!("{} no ha devuelto un reparto que se pueda usar.", agent.name());
                Failure::new(FailureKind::Other, message)
            })?;
            Ok((finished, Some(Plan { by: Some(agent), ..plan })))
        });
        match result {
            Ok((finished, plan)) => {
                if let Order::Review { author, .. } = order {
                    let last = state.job(id)?.last_message(agent);
                    let review = Content::Review { text: finished.message.clone(), author: *author };
                    match last {
                        Some(entry) => self.replace(state, id, entry, review)?,
                        None => self.push(state, id, Some(agent), review)?,
                    };
                }
                let lane = &mut state.job_mut(id)?.info.lanes[agent];
                lane.status = Status::Done;
                if order.edits() {
                    lane.report = Some(Report { at: now(), text: finished.message, changed_files });
                }
                if let Some(plan) = plan {
                    return self.accept(state, id, plan);
                }
            }
            Err(failure) => {
                let lane = &mut state.job_mut(id)?.info.lanes[agent];
                lane.status = Status::Failed;
                lane.failure = Some(failure.clone());
                self.push(state, id, Some(agent), Content::Failure(failure))?;
            }
        }
        if matches!(order, Order::Tasks { .. }) {
            self.advance(state, id)?;
        }
        self.changed(state, id)?;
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
        let job = state.job_mut(id)?;
        let reviewed = job.reviewed(lane, &content);
        let entry = job.add(lane, content);
        entry.reviewed = reviewed;
        let entry = entry.clone();
        let number = entry.id;
        self.emit(Event::Entry { job_id: id.into(), entry });
        Ok(number)
    }

    fn replace(&self, state: &mut State, id: &str, entry: u64, content: Content) -> Result<u64> {
        let job = state.job_mut(id)?;
        let lane = job.entries.iter().find(|e| e.id == entry).and_then(|e| e.lane);
        let reviewed = job.reviewed(lane, &content);
        let found = job.entries.iter_mut().find(|e| e.id == entry).context("entrada perdida")?;
        if found.content == content && found.reviewed == reviewed {
            return Ok(entry);
        }
        found.reviewed = reviewed;
        found.content = content;
        self.emit(Event::Entry { job_id: id.into(), entry: found.clone() });
        Ok(entry)
    }

    fn job_dir(&self, id: &str) -> PathBuf {
        self.inner.data.join("encargos").join(id)
    }

    fn save(&self, job: &Job) {
        self.save_as(job, disk::write);
    }

    fn save_as(&self, job: &Job, write: impl Fn(&Path, &[u8]) -> Result<()>) {
        let file = self.job_dir(&job.info.id).join("encargo.json");
        let saved = serde_json::to_vec(job).map_err(Into::into).and_then(|json| write(&file, &json));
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
        let (engine, project, settings) = (self.clone(), project.to_owned(), self.settings());
        tokio::task::spawn_blocking(move || {
            let mirror = Mirror::locate(&project, &engine.inner.data)?;
            let lock = {
                let projects = engine.inner.projects.lock();
                let mut projects = projects.unwrap_or_else(|poisoned| poisoned.into_inner());
                projects.entry(mirror.root().to_owned()).or_default().clone()
            };
            let _turn = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let _writing = Writing::new(&engine);
            mirror.prepare(&settings)?;
            work(&mirror)
        })
        .await?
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
            let mut workspace = engine.job(&job)?.info.lanes[agent].workspace.clone();
            let result = work(mirror, &mut workspace);
            let changes = workspace.as_ref().map(|workspace| changes_in(mirror, workspace));
            let changes = changes.transpose()?.unwrap_or_default();
            let mut state = engine.state();
            let lane = &mut state.job_mut(&job)?.info.lanes[agent];
            (lane.workspace, lane.changes) = (workspace, changes);
            engine.changed(&state, &job)?;
            result
        })
        .await
    }
}

/// Cuenta mientras existe: ver [`Engine::writing`].
struct Writing(Engine);

impl Writing {
    fn new(engine: &Engine) -> Self {
        engine.inner.writing.fetch_add(1, Ordering::SeqCst);
        Self(engine.clone())
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        self.0.inner.writing.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Qué entrada de la conversación corresponde a cada cosa que hace el programa.
#[derive(Default)]
struct RunLog {
    reviewing: bool,
    preview: Option<u64>,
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
        let lanes = Each::default();
        let info = JobInfo {
            id: id.clone(),
            project,
            title: title_of(text),
            lanes,
            plan: None,
            pipeline: None,
            alternatives: false,
        };
        self.jobs.insert(id.clone(), Job { info, entries: vec![] });
        id
    }

    fn check_installed(&self, agents: &[Agent]) -> Result<()> {
        if let Some(problem) = &self.tools.git_problem {
            return Err(anyhow!("{problem}"));
        }
        for agent in agents {
            if agent.is_local() {
                let chosen = &self.settings.agents[*agent];
                ensure!(
                    chosen.model.is_some() && chosen.endpoint.is_some(),
                    "Elige el modelo de {} en Ajustes.",
                    agent.name()
                );
                continue;
            }
            let found = self.tools.agents[*agent].program.is_some();
            ensure!(found, "Falta instalar el programa de {} (`{}`).", agent.name(), agent.program());
        }
        Ok(())
    }

    fn is_busy(&self, id: &str, agent: Agent) -> bool {
        self.running.contains_key(&(id.into(), agent))
    }

    /// Que las IA indicadas no estén trabajando.
    fn check_idle(&self, id: &str, agents: &[Agent]) -> Result<()> {
        self.job(id)?;
        ensure!(!self.delivering.contains(id), "Se están pasando cambios a tu proyecto. Espera un momento.");
        for agent in agents {
            let busy = self.is_busy(id, *agent);
            ensure!(!busy, "{} todavía está trabajando en este encargo.", agent.name());
        }
        Ok(())
    }

    /// Que además nadie esté revisando su copia, porque va a cambiar.
    fn check_free(&self, id: &str, agents: &[Agent]) -> Result<()> {
        self.check_idle(id, agents)?;
        for (reviewer, lane) in self.job(id)?.info.lanes.iter() {
            let Some(Order::Review { author, .. }) = lane.order else { continue };
            ensure!(
                !agents.contains(&author) || !self.is_busy(id, reviewer),
                "{} está revisando el trabajo de {}. Espera a que acabe o páralo.",
                reviewer.name(),
                author.name()
            );
        }
        Ok(())
    }
}

impl Job {
    fn reviewed(&self, lane: Option<Agent>, content: &Content) -> Option<String> {
        if matches!(content, Content::Review { .. }) {
            self.info.lanes[lane?].review_head.clone()
        } else {
            None
        }
    }

    fn add(&mut self, lane: Option<Agent>, content: Content) -> &mut Entry {
        let id = self.entries.last().map_or(1, |last| last.id + 1);
        self.entries.push(Entry {
            id,
            lane,
            at: now(),
            content,
            reviewed: None,
            participants: vec![],
            delivered: vec![],
        });
        self.entries.last_mut().unwrap()
    }

    /// Lo último que pidió el usuario y que le tocaba a `agent`.
    fn last_request(&self, agent: Agent) -> String {
        // Puede venir de otra, que no pudo acabarlo.
        let order = self.info.lanes[agent].order.as_ref();
        if let Some(Order::Message { text: request, .. } | Order::Tasks { request, .. }) = order {
            return request.clone();
        }
        let request = self.entries.iter().rev().find_map(|entry| match &entry.content {
            Content::Request { text, to } if to.contains(&agent) => Some(text.clone()),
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

    /// Lo que han contado las demás y `agent` aún no sabe, y de cuándo es lo último.
    fn news_for(&self, agent: Agent) -> (u64, Vec<News>) {
        let heard = self.info.lanes[agent].heard;
        let others = self.info.lanes.iter().filter(|(other, _)| *other != agent);
        let news = others.filter_map(|(who, lane)| {
            let report = lane.report.as_ref().filter(|report| report.at > heard)?;
            let delivered = self.entries.iter().any(|entry| {
                (entry.lane == Some(who) || entry.participants.contains(&who))
                    && entry.at >= report.at
                    && matches!(entry.content, Content::Applied { undone: false, .. })
            });
            let included = report.changed_files.then_some(delivered && lane.changes.is_empty());
            let text: String = report.text.chars().take(3000).collect();
            Some((report.at, News { who, report: text, included }))
        });
        news.fold((0, vec![]), |(latest, mut all), (at, news)| {
            all.push(news);
            (latest.max(at), all)
        })
    }
}

/// Sin repetir y siempre en el mismo orden.
fn in_order(agents: &[Agent]) -> Vec<Agent> {
    agents.iter().copied().collect::<std::collections::BTreeSet<_>>().into_iter().collect()
}

fn read_plan(finished: &Finished, request: &str, team: &[Agent]) -> Option<Plan> {
    let json = finished.structured.clone().or_else(|| find_json(&finished.message))?;
    let plan: Plan = serde_json::from_value(json).ok()?;
    let fine = !plan.tasks.is_empty() && plan.tasks.iter().all(|task| team.contains(&task.agent));
    fine.then(|| Plan { request: request.into(), team: team.to_vec(), ..plan })
}

fn title_of(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let mut title: String = line.chars().take(70).collect();
    if title.len() < line.len() {
        title = title.rsplit_once(' ').map_or(title.clone(), |(start, _)| start.to_owned()) + "…";
    }
    title
}

/// Lo que se sabe de un programa por cómo ha fallado.
fn state_after(failure: &Failure) -> Option<ToolState> {
    match failure.kind {
        FailureKind::LoggedOut => Some(ToolState::LoggedOut),
        FailureKind::NotInstalled => Some(ToolState::Missing),
        _ => None,
    }
}

fn models_in(known: &Option<Known>) -> Models {
    known.as_ref().map(|known| known.models.clone()).unwrap_or_default()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

/// Cambios de una IA que aún no están en el proyecto.
fn changes_in(mirror: &Mirror, workspace: &Workspace) -> Result<Vec<FileChange>> {
    if workspace.base == workspace.head {
        return Ok(vec![]);
    }
    Ok(mirror.diff(&workspace.base, &workspace.head)?.into_iter().map(|diff| diff.file).collect())
}

/// Lee los encargos guardados. Si Unified se cerró a medias, recoge lo que hubiera hecho cada
/// IA y lo deja dicho. Devuelve también avisos de los que no se puedan leer.
fn load_jobs(data: &Path, settings: &Settings) -> (HashMap<String, Job>, Vec<String>) {
    let Ok(dirs) = std::fs::read_dir(data.join("encargos")) else { return Default::default() };
    let mut warnings = vec![];
    let jobs = dirs
        .flatten()
        .filter_map(|dir| {
            let file = dir.path().join("encargo.json");
            let text = match std::fs::read(&file) {
                // Lo que queda de uno a medio borrar.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
                Err(e) => {
                    warnings.push(format!("No se puede leer un encargo: {e}. Está en {}.", file.display()));
                    return None;
                }
                Ok(text) => text,
            };
            let read = serde_json::from_slice(&text).and_then(|mut job| {
                upgrade(&mut job);
                serde_json::from_value::<Job>(job)
            });
            let mut job = read
                .inspect_err(|_| {
                    warnings.push(format!(
                        "Un encargo está dañado y no se puede abrir. Las copias con el trabajo de las IA siguen en {}.",
                        dir.path().display()
                    ));
                })
                .ok()?;
            if let Err(e) = delivery::recover(&mut job, &dir.path(), data, settings) {
                eprintln!("unified: no se pudo comprobar la última entrega: {e:#}");
            }
            for agent in job.info.lanes.iter().map(|(a, _)| a).collect::<Vec<_>>() {
                for id in job.unfinished(agent) {
                    if let Some(Content::Action(action)) =
                        job.entries.iter_mut().find(|e| e.id == id).map(|e| &mut e.content)
                    {
                        action.state = ActionState::Failed;
                    }
                }
                let project = job.info.project.clone();
                let lane = &mut job.info.lanes[agent];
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
            // Al reabrir nunca se lanzan etapas sin una orden del usuario.
            if job.info.pipeline.take().is_some() {
                job.add(
                    None,
                    Content::Notice { text: "Se cancelaron las etapas pendientes al cerrar Unified.".into() },
                );
            }
            Some((job.info.id.clone(), job))
        })
        .collect();
    (jobs, warnings)
}
