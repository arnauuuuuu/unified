//! El motor entero, con dos IA de mentira que obedecen al pie de la letra.
#![cfg(unix)]

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use unified_core::{
    agent::{Agent, FailureKind},
    engine::{Engine, Event, Target},
    job::{Content, Job, Status},
    mirror::Apply,
    settings::Settings,
};

struct Scene {
    _temp: tempfile::TempDir,
    engine: Engine,
    events: Arc<Mutex<Vec<Event>>>,
    dir: PathBuf,
    project: PathBuf,
}

impl Scene {
    async fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(temp.path()).unwrap();
        let project = dir.join("tienda");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("LEEME.md"), "# Tienda\n").unwrap();
        let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ia-de-prueba.sh");
        let mut settings = Settings::default();
        for (agent, name) in [(&mut settings.claude, "claude"), (&mut settings.gpt, "codex")] {
            std::os::unix::fs::symlink(fake, dir.join(name)).unwrap();
            agent.program = Some(dir.join(name));
        }
        settings.save(&dir.join("datos/ajustes.json")).unwrap();

        let events = Arc::new(Mutex::new(vec![]));
        let engine = Self::open(&dir, events.clone()).await;
        Self { _temp: temp, engine, events, dir, project }
    }

    async fn open(dir: &std::path::Path, events: Arc<Mutex<Vec<Event>>>) -> Engine {
        let engine =
            Engine::open(dir.join("datos"), move |event| events.lock().unwrap().push(event)).unwrap();
        engine.detect_tools().await;
        engine
    }

    fn send(&self, job: Option<&str>, target: Target, text: &str) -> String {
        self.engine.send(&self.project, job, target, text).unwrap()
    }

    async fn wait(&self, id: &str, ready: impl Fn(&Job) -> bool) -> Job {
        for _ in 0..500 {
            let job = self.engine.job(id).unwrap();
            if ready(&job) {
                return job;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no ha llegado al estado esperado: {:#?}", self.engine.job(id).unwrap());
    }

    async fn idle(&self, id: &str) -> Job {
        self.wait(id, |job| Agent::ALL.iter().all(|a| job.info.lane(*a).status != Status::Working)).await
    }

    /// Si sigue en marcha el proceso apuntado en un archivo.
    fn is_alive(&self, file: &str) -> bool {
        let pid = fs::read_to_string(self.dir.join(file)).unwrap();
        let ps = std::process::Command::new("ps").args(["-o", "stat=", "-p", pid.trim()]).output().unwrap();
        let state = String::from_utf8_lossy(&ps.stdout).trim().to_owned();
        !state.is_empty() && !state.starts_with('Z') // Z: ya ha muerto, falta que el sistema lo apunte.
    }

    /// Lo que ha recibido una IA: argumentos y mensajes.
    fn log(&self, who: &str) -> String {
        fs::read_to_string(self.dir.join(format!("{who}.log"))).unwrap()
    }
}

fn files(job: &Job, agent: Agent) -> Vec<&str> {
    job.info.lane(agent).changes.iter().map(|file| file.path.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn reparte_trabajan_a_la_vez_y_se_junta_todo() {
    let scene = Scene::new().await;
    let id = scene.send(None, Target::Split, "Una tienda con IVA");
    let plan = scene.wait(&id, |job| job.info.plan.is_some()).await.info.plan.unwrap();
    assert_eq!(plan.tasks.len(), 2);

    // Cada una espera a la otra: si fueran por turnos, esto no acabaría nunca.
    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Claude), ["portada.html"]);
    assert_eq!(files(&job, Agent::Gpt), ["iva.js"]);
    assert!(!scene.project.join("portada.html").exists(), "nada llega al proyecto sin permiso");
    assert!(scene.log("gpt").contains("De esto se encarga Claude; no lo hagas tú:\n- Portada"));

    for agent in Agent::ALL {
        assert!(matches!(scene.engine.apply(&id, agent).await.unwrap(), Apply::Done { .. }));
    }
    assert_eq!(fs::read_to_string(scene.project.join("portada.html")).unwrap(), "portada\n");
    assert_eq!(fs::read_to_string(scene.project.join("iva.js")).unwrap(), "iva\n");

    // Deshacer solo una de las dos entregas.
    let job = scene.engine.job(&id).unwrap();
    let applied = |e: &&unified_core::job::Entry| matches!(e.content, Content::Applied { .. });
    let first = job.entries.iter().find(applied).unwrap();
    assert_eq!(first.lane, Some(Agent::Claude));
    scene.engine.undo(&id, first.id).await.unwrap();
    assert!(!scene.project.join("portada.html").exists() && scene.project.join("iva.js").exists());

    scene.engine.remove(&id).await.unwrap();
    assert!(!scene.dir.join("datos/encargos").join(&id).exists());
    assert_eq!(fs::read_dir(scene.dir.join("datos/espejos")).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn parar_mata_tambien_lo_que_haya_lanzado_y_guarda_lo_hecho() {
    let scene = Scene::new().await;
    let id = scene.send(
        None,
        Target::Claude,
        "claude: echo a medias > a.txt; sleep 300 & echo $! > \"$here/pid\"; touch \"$here/ya\"; wait",
    );
    scene.wait(&id, |_| scene.dir.join("ya").exists()).await;
    scene.engine.stop(&id, Some(Agent::Claude));
    let job = scene.idle(&id).await;
    assert_eq!(job.info.claude.failure.as_ref().unwrap().kind, FailureKind::Stopped);
    assert_eq!(files(&job, Agent::Claude), ["a.txt"]);

    assert!(!scene.is_alive("pid"));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_deja_servidores_olvidados() {
    let scene = Scene::new().await;
    let forget = "claude: sleep 300 > /dev/null 2>&1 & echo $! > \"$here/pid\"";
    scene.idle(&scene.send(None, Target::Claude, forget)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!scene.is_alive("pid"));
}

#[tokio::test(flavor = "multi_thread")]
async fn si_una_se_queda_sin_uso_sigue_la_otra() {
    let scene = Scene::new().await;
    let id = scene.send(None, Target::Claude, "Haz el menú\nclaude: sin_uso\ngpt: echo menú > menu.js");
    let job = scene.idle(&id).await;
    assert_eq!(job.info.claude.failure.as_ref().unwrap().kind, FailureKind::UsageLimit);

    scene.engine.retry(&id, Agent::Claude, true).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!((job.info.claude.status, job.info.gpt.status), (Status::Idle, Status::Done));
    assert_eq!(files(&job, Agent::Gpt), ["menu.js"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn una_revisa_a_la_otra_y_le_pasa_lo_que_encuentra() {
    let scene = Scene::new().await;
    let id = scene.send(
        None,
        Target::Claude,
        "Haz el menú\nclaude: echo menu > menu.js\n\
         gpt: pwd > \"$here/donde\"; while [ ! -e \"$here/sigue\" ]; do sleep 0.02; done; acaba 'Falta el enlace.'",
    );
    scene.idle(&id).await;
    scene.engine.review(&id, Agent::Claude).unwrap();
    scene.wait(&id, |_| scene.dir.join("donde").exists()).await;
    let busy = scene.engine.send(&scene.project, Some(&id), Target::Claude, "Otra cosa");
    assert!(busy.unwrap_err().to_string().contains("GPT está revisando"), "no se le cambia el suelo");
    fs::write(scene.dir.join("sigue"), "").unwrap();
    let job = scene.idle(&id).await;

    let copy = job.info.claude.workspace.as_ref().unwrap().dir.display().to_string();
    assert_eq!(fs::read_to_string(scene.dir.join("donde")).unwrap().trim(), copy);
    assert!(scene.log("gpt").contains("--sandbox read-only"), "revisa sin poder tocar nada");
    let review = Content::Review { text: "Falta el enlace.".into() };
    assert!(job.entries.iter().any(|e| e.lane == Some(Agent::Gpt) && e.content == review));

    scene.engine.fix(&id, Agent::Gpt).unwrap();
    scene.idle(&id).await;
    let log = scene.log("claude");
    let (_, second) = log.rsplit_once("== ").unwrap();
    assert!(second.contains("--resume sesion-claude"), "sigue en la misma conversación");
    assert!(second.contains("<revision>\nFalta el enlace.\n</revision>"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_una_se_entera_de_lo_que_ha_hecho_la_otra() {
    let scene = Scene::new().await;
    let id = scene.send(None, Target::Claude, "claude: echo a > a.txt");
    scene.idle(&id).await;
    scene.engine.apply(&id, Agent::Claude).await.unwrap();
    scene.send(Some(&id), Target::Gpt, "gpt: cat a.txt > visto.txt");
    let job = scene.idle(&id).await;
    assert!(scene.log("gpt").contains("Hecho por claude.\n</informe>\nSus cambios ya están en tu copia."));
    assert_eq!(files(&job, Agent::Gpt), ["visto.txt"], "lo de Claude no cuenta como suyo");

    scene.send(Some(&id), Target::Gpt, "¿Seguro?");
    scene.idle(&id).await;
    let log = scene.log("gpt");
    assert!(log.ends_with("resume sesion-gpt -\n¿Seguro?\n"), "no se le repite: {log}");
}

#[tokio::test(flavor = "multi_thread")]
async fn de_dos_versiones_se_elige_una_y_se_descarta_la_otra() {
    let scene = Scene::new().await;
    let id = scene.send(
        None,
        Target::Both,
        "claude: echo uno > menu.js\ngpt: echo dos > menu.js; echo x > resto.js",
    );
    scene.idle(&id).await;
    scene.engine.apply(&id, Agent::Claude).await.unwrap();
    let clash = scene.engine.apply(&id, Agent::Gpt).await.unwrap();
    assert_eq!(clash, Apply::Conflicts { files: vec!["menu.js".into()] });

    scene.engine.discard(&id, Agent::Gpt).await.unwrap();
    let job = scene.engine.job(&id).unwrap();
    assert!(files(&job, Agent::Gpt).is_empty());
    let copy = &job.info.gpt.workspace.as_ref().unwrap().dir;
    assert_eq!(fs::read_to_string(copy.join("menu.js")).unwrap(), "uno\n");
    assert!(!copy.join("resto.js").exists());

    for (message, told) in [("¿Qué tal?", true), ("¿Y ahora?", false)] {
        scene.send(Some(&id), Target::Gpt, message);
        scene.idle(&id).await;
        let log = scene.log("gpt");
        let last = log.rsplit_once("== ").unwrap().1;
        assert_eq!(last.contains("ha descartado los cambios que hiciste"), told, "{last}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sin_modo_automatico_claude_sigue_pero_avisa() {
    let scene = Scene::new().await;
    fs::write(scene.dir.join("sin-auto"), "").unwrap();
    let id = scene.send(None, Target::Claude, "claude: echo a > a.txt");
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Claude), ["a.txt"]);
    assert!(
        job.entries
            .iter()
            .any(|e| matches!(&e.content, Content::Notice { text } if text.contains("modo automático")))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_toque_el_usuario_en_la_copia_tambien_cuenta() {
    let scene = Scene::new().await;
    let id = scene.send(None, Target::Claude, "claude: echo a > a.txt");
    let job = scene.idle(&id).await;
    let copy = job.info.claude.workspace.unwrap().dir;
    fs::write(copy.join("a.txt"), "a mano\n").unwrap();
    fs::write(copy.join("mio.txt"), "mío\n").unwrap();

    let seen = scene.engine.diff(&id, Agent::Claude, None).await.unwrap();
    assert_eq!(seen.iter().map(|d| d.file.path.as_str()).collect::<Vec<_>>(), ["a.txt", "mio.txt"]);
    fs::write(copy.join("ultimo.txt"), "x\n").unwrap();
    scene.engine.apply(&id, Agent::Claude).await.unwrap();
    assert_eq!(fs::read_to_string(scene.project.join("a.txt")).unwrap(), "a mano\n");
    assert!(scene.project.join("mio.txt").exists() && scene.project.join("ultimo.txt").exists());
    let applied = scene.engine.job(&id).unwrap().entries.pop().unwrap().content;
    assert!(matches!(applied, Content::Applied { files: 3, .. }), "{applied:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn al_reabrir_tras_un_corte_esta_todo_y_se_sabe_que_quedo_a_medias() {
    let scene = Scene::new().await;
    let text = "claude: echo a > a.txt; touch \"$here/ya\"; sleep 300\ngpt: echo b > b.txt";
    let id = scene.send(None, Target::Both, text);
    scene.wait(&id, |job| job.info.gpt.status == Status::Done && scene.dir.join("ya").exists()).await;

    // El encargo tal como estaba en el disco: es lo que quedaría si se fuera la luz ahora.
    let file = scene.dir.join("datos/encargos").join(&id).join("encargo.json");
    let saved = fs::read(&file).unwrap();
    let Scene { _temp, engine, dir, project, .. } = scene;
    engine.shutdown().await;
    assert!(!engine.busy());
    drop(engine);
    fs::write(&file, saved).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    let again = Scene::open(&dir, Arc::default()).await;
    let job = again.job(&id).unwrap();
    assert_eq!(again.jobs(&project).len(), 1);
    let failure = job.info.claude.failure.clone().unwrap();
    assert_eq!(failure.kind, FailureKind::Stopped);
    assert_eq!(job.entries.last().unwrap().content, Content::Failure(failure), "y se explica");
    assert_eq!(job.info.claude.session.as_deref(), Some("sesion-claude"), "podrá seguir donde estaba");
    assert_eq!(files(&job, Agent::Claude), ["a.txt"], "lo que llevaba hecho no se pierde");
    assert_eq!(files(&job, Agent::Gpt), ["b.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn solo_se_abre_una_vez() {
    let scene = Scene::new().await;
    let second = Engine::open(scene.dir.join("datos"), |_| {});
    assert_eq!(second.err().unwrap().to_string(), "Unified ya está abierto.");
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_se_ve_en_pantalla_coincide_con_lo_guardado() {
    let scene = Scene::new().await;
    let id = scene.send(None, Target::Both, "claude: echo a > a.txt\ngpt: echo b > b.txt");
    let job = scene.idle(&id).await;
    let mut shown = std::collections::BTreeMap::new();
    let mut info = None;
    for event in scene.events.lock().unwrap().iter() {
        match event {
            Event::Entry { entry, .. } => drop(shown.insert(entry.id, serde_json::to_value(entry).unwrap())),
            Event::Job { job } => info = Some(serde_json::to_value(job).unwrap()),
            Event::Removed { .. } => unreachable!(),
        }
    }
    let saved: Vec<_> = job.entries.iter().map(|entry| serde_json::to_value(entry).unwrap()).collect();
    assert_eq!(shown.into_values().collect::<Vec<_>>(), saved);
    assert_eq!(info, Some(serde_json::to_value(&job.info).unwrap()));
}
