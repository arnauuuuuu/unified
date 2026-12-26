//! Cada etapa comienza cuando todas las tareas de la anterior han terminado bien.
use super::*;
use crate::job::FINAL_REVIEW;

pub(super) fn validate(tasks: &[Task]) -> Result<()> {
    ensure!(tasks.iter().any(|t| t.stage == 1), "Hace falta una tarea en la etapa 1.");
    for task in tasks {
        ensure!((1..=FINAL_REVIEW).contains(&task.stage), "Etapa desconocida.");
        ensure!(
            !tasks.iter().any(|t| t.agent == task.agent && t.stage != task.stage),
            "Asigna todas las tareas de {} a una sola etapa.",
            task.agent.name()
        );
    }
    Ok(())
}

impl Engine {
    pub fn cancel_stages(&self, id: &str) -> Result<()> {
        let mut state = self.state();
        if state.job_mut(id)?.info.pipeline.take().is_some() {
            self.push(
                &mut state,
                id,
                None,
                Content::Notice {
                    text: "Etapas pendientes canceladas. Se conserva el trabajo en curso.".into(),
                },
            )?;
            self.changed(&state, id)?;
            self.save(state.job(id)?);
        }
        Ok(())
    }

    pub(super) fn advance(&self, state: &mut State, id: &str) -> Result<()> {
        let info = &state.job(id)?.info;
        let Some(plan) = &info.pipeline else { return Ok(()) };
        if plan.tasks.iter().any(|t| t.stage == plan.current && info.lanes[t.agent].status != Status::Done) {
            return Ok(());
        }
        let next = plan.tasks.iter().map(|t| t.stage).filter(|s| *s > plan.current).min();
        let Some(next) = next else {
            state.job_mut(id)?.info.pipeline = None;
            return Ok(());
        };
        let agents: Vec<_> = plan.tasks.iter().filter(|t| t.stage == next).map(|t| t.agent).collect();
        if let Err(e) = state.check_free(id, &agents).and_then(|_| state.check_installed(&agents)) {
            state.job_mut(id)?.info.pipeline = None;
            self.push(
                state,
                id,
                None,
                Content::Notice { text: format!("Se cancelaron las etapas pendientes. {e}") },
            )?;
            return Ok(());
        }
        let mut plan = plan.clone();
        plan.current = next;
        state.job_mut(id)?.info.pipeline = Some(plan.clone());
        self.launch_stage(state, id, plan.request, plan.tasks, next)
    }

    pub(super) async fn prepare_stage(
        &self,
        id: &str,
        agent: Agent,
        stage: u8,
        tasks: &[Task],
    ) -> Result<(PathBuf, Vec<String>, Option<tempfile::TempDir>)> {
        let earlier =
            in_order(&tasks.iter().filter(|t| t.stage < stage).map(|t| t.agent).collect::<Vec<_>>());
        let project = self.job(id)?.info.project;
        let (engine, id) = (self.clone(), id.to_owned());
        self.with_mirror(&project, move |mirror| {
            let snapshots = engine.snapshots(mirror, &id, &earlier)?;
            if stage == FINAL_REVIEW {
                let trial = snapshots.trial(mirror)?;
                ensure!(
                    trial.conflicts.is_empty(),
                    "La revisión conjunta espera a que se resuelvan los conflictos en {}.",
                    trial.conflicts.join(", ")
                );
                let temp = tempfile::tempdir_in(&engine.inner.data)?;
                let cwd = mirror.export(&trial.stamp.result, temp.path(), vec![])?;
                // La copia propia de la revisora no ha recibido estos archivos.
                return Ok((cwd, vec![], Some(temp)));
            }
            let inputs = snapshots.copies.iter().map(|(a, w)| (*a, w.head.clone())).collect();
            let sources = snapshots
                .copies
                .into_iter()
                .filter(|(a, _)| !snapshots.inherited.contains(a))
                .map(|(_, w)| w)
                .collect::<Vec<_>>();
            let target = engine.inherit(mirror, &id, agent, &sources)?;
            let mut state = engine.state();
            state.job_mut(&id)?.info.lanes[agent].inputs = inputs;
            engine.save(state.job(&id)?);
            Ok((mirror.cwd(&target), vec![], None))
        })
        .await
    }

    fn inherit(&self, mirror: &Mirror, id: &str, agent: Agent, sources: &[Workspace]) -> Result<Workspace> {
        let mut target = match self.job(id)?.info.lanes[agent].workspace.clone() {
            Some(copy) => copy,
            None => {
                let dir = self.job_dir(id).join(agent.id()).join(mirror.name());
                let copy = mirror.create(dir, &self.settings())?;
                self.state().job_mut(id)?.info.lanes[agent].workspace = Some(copy.clone());
                copy
            }
        };
        mirror.inherit(&mut target, sources)?;
        let changes = changes_in(mirror, &target)?;
        let mut state = self.state();
        let lane = &mut state.job_mut(id)?.info.lanes[agent];
        lane.workspace = Some(target.clone());
        lane.changes = changes;
        self.changed(&state, id)?;
        self.save(state.job(id)?);
        Ok(target)
    }

    pub async fn handoff(&self, id: &str, from: Agent, to: Agent) -> Result<()> {
        ensure!(from != to, "Elige otra IA.");
        let project = self.job(id)?.info.project;
        let (engine, id) = (self.clone(), id.to_owned());
        self.with_mirror(&project, move |mirror| {
            {
                let state = engine.state();
                state.check_free(&id, &[from, to])?;
                state.check_installed(&[to])?;
                let info = &state.job(&id)?.info;
                ensure!(info.pipeline.is_none(), "Cancela las etapas pendientes antes del relevo.");
                let lane = &info.lanes[from];
                let transferable = matches!(lane.order, Some(Order::Message { .. } | Order::Tasks { .. }))
                    && lane.order.as_ref().is_some_and(Order::edits);
                ensure!(
                    lane.status == Status::Failed && transferable,
                    "Este turno no admite relevo con archivos."
                );
            }
            let sources = engine.snapshots(mirror, &id, &[from])?;
            let source = &sources.copies[0].1;
            let context = handoff_context(&engine.job(&id)?, from);
            engine.inherit(mirror, &id, to, std::slice::from_ref(source))?;
            let mut state = engine.state();
            let lane = &mut state.job_mut(&id)?.info.lanes[to];
            lane.inputs.retain(|(who, _)| *who != from);
            lane.inputs.push((from, source.head.clone()));
            engine.retry_locked(&mut state, &id, from, Some(to), Some(context))
        })
        .await
    }
}

fn handoff_context(job: &Job, from: Agent) -> String {
    let lane = &job.info.lanes[from];
    let failure = lane.failure.as_ref().map_or("", |f| &f.message);
    let last = job
        .entries
        .iter()
        .rev()
        .take_while(|e| e.at >= lane.since)
        .find_map(|e| match &e.content {
            Content::Action(a) if e.lane == Some(from) && a.kind == ActionKind::Command => {
                Some(format!("Último comando de {} ({:?}): {}", from.name(), a.state, a.label))
            }
            _ => None,
        })
        .unwrap_or_default();
    format!(
        "Continúa el trabajo de {}. Ya tienes sus cambios en tu copia. Comprueba qué falta.\n\
        <relevo>\n{}\n{}\n</relevo>",
        from.name(),
        failure.chars().take(500).collect::<String>(),
        last.chars().take(500).collect::<String>()
    )
}
