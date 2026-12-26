//! Entregas conjuntas y pruebas locales sobre una copia efímera.
use super::*;
use crate::{
    mirror::{Stamp, Trial},
    process::Process,
};
use std::process::Stdio;
use tokio::io::{AsyncRead, AsyncReadExt};

#[derive(Serialize)]
pub struct Check {
    pub passed: bool,
    pub output: String,
}

pub(super) struct Snapshots {
    pub copies: Vec<(Agent, Workspace)>,
    pub inherited: Vec<Agent>,
}

impl Snapshots {
    pub fn trial(&self, mirror: &Mirror) -> Result<Trial> {
        mirror.trial(&self.copies, &self.inherited)
    }
}

impl Engine {
    /// Se llama con el cerrojo del espejo. Recoge también ediciones manuales.
    pub(super) fn snapshots(&self, mirror: &Mirror, id: &str, agents: &[Agent]) -> Result<Snapshots> {
        ensure!(!agents.is_empty(), "Elige al menos una propuesta.");
        let mut copies = vec![];
        let mut inherited = vec![];
        let info = {
            let state = self.state();
            state.check_free(id, agents)?;
            state.job(id)?.info.clone()
        };
        for agent in agents {
            let mut copy = info.lanes[*agent].workspace.clone().context("Todavía no hay copia.")?;
            let saved = copy.head.clone();
            mirror.record(&mut copy)?;
            if saved != copy.head {
                let changes = changes_in(mirror, &copy)?;
                let mut state = self.state();
                let lane = &mut state.job_mut(id)?.info.lanes[*agent];
                lane.workspace = Some(copy.clone());
                lane.changes = changes;
                self.changed(&state, id)?;
                self.save(state.job(id)?);
            }
            copies.push((*agent, copy));
        }
        // Un resultado posterior ya contiene sus requisitos. No aplicar dos veces.
        for agent in agents {
            for (who, version) in &info.lanes[*agent].inputs {
                if let Some((_, source)) = copies.iter().find(|(a, _)| a == who) {
                    ensure!(
                        &source.head == version,
                        "{} ha cambiado desde que trabajó {}. Actualiza la etapa dependiente.",
                        who.name(),
                        agent.name()
                    );
                    inherited.push(*who);
                }
            }
        }
        Ok(Snapshots { copies, inherited })
    }

    pub async fn trial(&self, id: &str, agents: &[Agent]) -> Result<Trial> {
        let project = self.job(id)?.info.project;
        let (engine, id, agents) = (self.clone(), id.to_owned(), in_order(agents));
        self.with_mirror(&project, move |mirror| engine.snapshots(mirror, &id, &agents)?.trial(mirror)).await
    }

    fn revalidate(&self, mirror: &Mirror, id: &str, stamp: &Stamp) -> Result<(Snapshots, Trial)> {
        let agents = in_order(&stamp.copies.iter().map(|(a, _, _)| *a).collect::<Vec<_>>());
        let snapshots = self.snapshots(mirror, id, &agents)?;
        let trial = snapshots.trial(mirror)?;
        ensure!(trial.conflicts.is_empty(), "Todavía hay conflictos.");
        ensure!(&trial.stamp == stamp, "Han cambiado el proyecto o las copias. Repite el ensayo.");
        Ok((snapshots, trial))
    }

    pub async fn deliver(&self, id: &str, stamp: Stamp) -> Result<Apply> {
        let project = self.job(id)?.info.project;
        let (engine, id) = (self.clone(), id.to_owned());
        self.with_mirror(&project, move |mirror| {
            let (snapshots, trial) = engine.revalidate(mirror, &id, &stamp)?;
            let agents: Vec<Agent> = snapshots.copies.iter().map(|(agent, _)| *agent).collect();
            let _delivering = Delivering::new(&engine, &id, &agents)?;
            engine.write_delivery(mirror, &id, &agents, &snapshots, &trial)
        })
        .await
    }

    /// Mientras escribe no tiene bloqueado el motor: con muchos archivos se tarda, y la ventana
    /// tiene que poder contestar.
    fn write_delivery(
        &self,
        mirror: &Mirror,
        id: &str,
        agents: &[Agent],
        snapshots: &Snapshots,
        trial: &Trial,
    ) -> Result<Apply> {
        // Antes de tocar el proyecto, dejar en disco lo necesario para deshacer.
        let pending = self.job_dir(id).join("entrega.json");
        let mut job = self.job(id)?;
        let dirs: Vec<&Path> = snapshots.copies.iter().map(|(_, copy)| copy.dir.as_path()).collect();
        let mut entry = None;
        let done = mirror.deliver(trial, &dirs, |before, after| {
            let work = |(agent, copy): &(Agent, Workspace)| Delivered {
                agent: *agent,
                base: copy.base.clone(),
                head: copy.head.clone(),
                inputs: job.info.lanes[*agent].inputs.clone(),
            };
            let delivered = snapshots.copies.iter().map(work).collect();
            let content = Content::Applied {
                before: before.into(),
                after: after.into(),
                files: trial.files.len(),
                undone: false,
            };
            let new = job.add(Some(agents[0]), content);
            (new.participants, new.delivered) = (agents.to_vec(), delivered);
            disk::write(&pending, &serde_json::to_vec(new)?)?;
            entry = Some(new.clone());
            Ok(())
        })?;
        let mut state = self.state();
        let job = state.job_mut(id)?;
        mark_delivered(job, agents);
        if let Some(entry) = entry {
            let entry = job.append(entry);
            self.emit(Event::Entry { job_id: id.into(), entry });
        }
        self.changed(&state, id)?;
        disk::write(&self.job_dir(id).join("encargo.json"), &serde_json::to_vec(state.job(id)?)?)
            .context("Se aplicaron los cambios. Se intentará recuperar el historial al abrir Unified.")?;
        let _ = std::fs::remove_file(pending);
        Ok(done)
    }

    pub async fn review_diff(&self, id: &str, entry: u64) -> Result<Vec<FileDiff>> {
        let job = self.job(id)?;
        let review = job.entries.iter().find(|e| e.id == entry).context("Falta la revisión.")?;
        let Content::Review { author, .. } = review.content else {
            return Err(anyhow!("No es una revisión."));
        };
        self.state().check_free(id, &[author])?;
        let before =
            review.reviewed.clone().context("Esta revisión antigua no guarda la versión. Pide otra.")?;
        self.with_workspace(id, author, move |mirror, copy| {
            let copy = copy.as_mut().context("Falta la copia.")?;
            mirror.record(copy)?;
            mirror.diff(&before, &copy.head)
        })
        .await
    }

    pub fn stop_check(&self, id: &str) {
        if let Some(stop) = self.state().checks.get(id) {
            stop.cancel();
        }
    }

    /// La ventana confirma la orden completa antes de llegar aquí. No se interpreta
    /// el texto con una shell. Se ejecuta un programa con argumentos explícitos.
    /// Con `shared`, la copia temporal lleva enlazadas las carpetas que se comparten con las IA.
    pub async fn check(
        &self,
        id: &str,
        stamp: Stamp,
        command: &str,
        baseline: bool,
        shared: bool,
    ) -> Result<Check> {
        let args =
            shlex::split(command).filter(|a| !a.is_empty()).context("Revisa el comando y las comillas.")?;
        let project = self.job(id)?.info.project;
        let stop = CancellationToken::new();
        {
            let mut state = self.state();
            ensure!(!state.checks.contains_key(id), "Ya hay una comprobación en curso.");
            state.checks.insert(id.into(), stop.clone());
        }
        let link = if shared { self.settings().profile(&project).link } else { vec![] };
        let result = self.run_check(id, &project, stamp, args, baseline, link, &stop).await;
        self.state().checks.remove(id);
        result
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_check(
        &self,
        id: &str,
        project: &Path,
        stamp: Stamp,
        args: Vec<String>,
        baseline: bool,
        link: Vec<String>,
        stop: &CancellationToken,
    ) -> Result<Check> {
        let (engine, job) = (self.clone(), id.to_owned());
        let (_dir, cwd) = self
            .with_mirror(project, move |mirror| {
                let (_, trial) = engine.revalidate(mirror, &job, &stamp)?;
                let dir = tempfile::tempdir_in(&engine.inner.data)?;
                let tree = if baseline { &trial.stamp.project } else { &trial.stamp.result };
                let cwd = mirror.export(tree, dir.path(), link)?;
                Ok((dir, cwd))
            })
            .await?;
        ensure!(!stop.is_cancelled(), "Prueba cancelada.");
        let mut cmd = tokio::process::Command::new(&args[0]);
        cmd.args(&args[1..])
            .current_dir(cwd)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for key in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "SYSTEMROOT",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "LANG",
            "PATHEXT",
            "COMSPEC",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        if !self.state().tools.path.is_empty() {
            cmd.env("PATH", &self.state().tools.path);
        }
        let mut process = Process::spawn(&mut cmd).context("No se pudo ejecutar la prueba")?;
        let out = tokio::spawn(tail(process.child.stdout.take().unwrap()));
        let err = tokio::spawn(tail(process.child.stderr.take().unwrap()));
        let status = tokio::select! {
            _ = stop.cancelled() => Err(anyhow!("Prueba cancelada.")),
            _ = tokio::time::sleep(Duration::from_secs(120)) => Err(anyhow!("La prueba superó dos minutos.")),
            result = process.child.wait() => result.map_err(Into::into)
        };
        process.stop().await;
        let status = status?;
        let output = tokio::time::timeout(Duration::from_secs(2), async {
            format!("{}\n{}", out.await.unwrap_or_default(), err.await.unwrap_or_default())
        })
        .await
        .unwrap_or_default();
        Ok(Check { passed: status.success(), output: output.trim().to_owned() })
    }
}

/// Mientras existe, no se puede poner a trabajar a nadie en ese encargo.
struct Delivering(Engine, String);

impl Delivering {
    fn new(engine: &Engine, id: &str, agents: &[Agent]) -> Result<Self> {
        let mut state = engine.state();
        state.check_free(id, agents)?;
        ensure!(state.job(id)?.info.pipeline.is_none(), "Espera a que acaben las etapas.");
        state.delivering.insert(id.to_owned());
        Ok(Self(engine.clone(), id.to_owned()))
    }
}

impl Drop for Delivering {
    fn drop(&mut self) {
        self.0.state().delivering.remove(&self.1);
    }
}

impl Job {
    /// Añade una entrada ya hecha. Le toca el número siguiente al último que haya ahora.
    fn append(&mut self, mut entry: Entry) -> Entry {
        entry.id = self.entries.last().map_or(1, |last| last.id + 1);
        self.entries.push(entry.clone());
        entry
    }

    fn has_delivery(&self, wanted: &str) -> bool {
        self.entries.iter().any(|e| matches!(&e.content, Content::Applied { after, .. } if after == wanted))
    }
}

async fn tail(mut pipe: impl AsyncRead + Unpin) -> String {
    let mut buffer = [0; 4096];
    let mut bytes = vec![];
    while let Ok(n) = pipe.read(&mut buffer).await {
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..n]);
        if bytes.len() > 8192 {
            bytes.drain(..bytes.len() - 8192);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn mark_delivered(job: &mut Job, agents: &[Agent]) {
    for agent in agents {
        let lane = &mut job.info.lanes[*agent];
        // El siguiente turno recoge el resto de la entrega sin forzar un checkout ahora.
        if let Some(copy) = &mut lane.workspace {
            copy.base = copy.head.clone();
        }
        lane.changes.clear();
        lane.inputs.clear();
    }
}

/// Si hubo un corte, solo damos por entregado el resultado exacto del ensayo.
/// Nunca se modifica el proyecto al reabrir Unified.
pub(super) fn recover(job: &mut Job, dir: &Path, data: &Path, settings: &Settings) -> Result<()> {
    let path = dir.join("entrega.json");
    if !path.exists() {
        return Ok(());
    }
    let entry: Entry = serde_json::from_slice(&std::fs::read(&path)?)?;
    if let Content::Applied { before, after, .. } = &entry.content
        && !job.has_delivery(after)
    {
        let mirror = Mirror::open(&job.info.project, data, settings)?;
        match mirror.delivered(before, after)? {
            Some(true) => {
                mark_delivered(job, &entry.participants);
                job.append(entry);
            }
            Some(false) => {}
            None => {
                let text = "La entrega se interrumpió y el proyecto cambió. \
                            Revisa los archivos antes de repetir el ensayo.";
                job.add(None, Content::Notice { text: text.into() });
            }
        }
        disk::write(&dir.join("encargo.json"), &serde_json::to_vec(job)?)?;
    }
    std::fs::remove_file(path)?;
    Ok(())
}
