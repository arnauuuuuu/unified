//! El motor entero, con IA de mentira que obedecen al pie de la letra.

use std::{
    fmt::Debug,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

use unified_core::{
    agent::{Agent, FailureKind},
    engine::{Engine, Event},
    job::{Content, Entry, Job, Plan, Status},
    local::{self, Local},
    mirror::Apply,
    models::Models,
    settings::Settings,
    tools::ToolState,
};

const CLAUDE: &[Agent] = &[Agent::Claude];
const GPT: &[Agent] = &[Agent::Gpt];
const PAIR: &[Agent] = &[Agent::Claude, Agent::Gpt];
const THREE: &[Agent] = &[Agent::Claude, Agent::Gpt, Agent::Kimi];

struct Scene {
    _temp: Option<tempfile::TempDir>,
    engine: Engine,
    events: Arc<Mutex<Vec<Event>>>,
    dir: PathBuf,
    project: PathBuf,
}

/// Espera a que el motor se cierre del todo: lo que tenga a medias, como preguntar los modelos, lo
/// mantiene abierto un rato más.
async fn closed(dir: &Path) {
    let lock = dir.join("datos/abierto");
    until(|| fs::File::open(&lock).unwrap().try_lock().is_ok(), |free| *free).await;
}

/// Espera a que lo que se mira esté como se quiere.
async fn until<T: Debug>(look: impl Fn() -> T, ready: impl Fn(&T) -> bool) -> T {
    for _ in 0..1500 {
        let now = look();
        if ready(&now) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no ha llegado a estar como se esperaba: {:#?}", look());
}

impl Scene {
    async fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let scene = Self::at(temp.path()).await;
        Self { _temp: Some(temp), ..scene }
    }

    async fn at(dir: &Path) -> Self {
        let dir = dunce::canonicalize(dir).unwrap();
        let project = dir.join("tienda");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("LEEME.md"), "# Tienda\n").unwrap();
        let mut settings = Settings::default();
        for agent in Agent::CLI {
            settings.agents[agent].program = Some(install(&dir, agent.program()));
        }
        settings.save(&dir.join("datos/ajustes.json")).unwrap();

        let events = Arc::new(Mutex::new(vec![]));
        let engine = Self::open(&dir, events.clone()).await;
        Self { _temp: None, engine, events, dir, project }
    }

    async fn open(dir: &Path, events: Arc<Mutex<Vec<Event>>>) -> Engine {
        let engine =
            Engine::open(dir.join("datos"), move |event| events.lock().unwrap().push(event)).unwrap();
        engine.detect_tools().await;
        engine.ask_models();
        engine
    }

    /// Manda lo mismo a `agents`.
    fn send(&self, job: Option<&str>, agents: &[Agent], text: &str) -> String {
        self.engine.send(&self.project, job, agents, false, text).unwrap()
    }

    /// Pide un reparto entre `agents` y espera a tenerlo.
    async fn split(&self, agents: &[Agent], text: &str) -> (String, Plan) {
        let id = self.engine.send(&self.project, None, agents, true, text).unwrap();
        let plan = self.wait(&id, |job| job.info.plan.is_some()).await.info.plan.unwrap();
        (id, plan)
    }

    fn set_local(&self, local: Local) {
        let settings = Settings { local: Some(local), ..self.engine.settings() };
        self.engine.save_settings(settings).unwrap();
    }

    async fn wait(&self, id: &str, ready: impl Fn(&Job) -> bool) -> Job {
        until(|| self.engine.job(id).unwrap(), ready).await
    }

    async fn idle(&self, id: &str) -> Job {
        self.wait(id, |job| job.info.lanes.iter().all(|(_, lane)| lane.status != Status::Working)).await
    }

    /// Pone en marcha a estas, y cambia lo que haga falta en sus ajustes.
    async fn set_team(&self, team: &[Agent], change: impl Fn(&mut Settings)) {
        let mut settings = Settings { team: team.into(), ..self.engine.settings() };
        change(&mut settings);
        self.engine.save_settings(settings).unwrap();
        self.engine.detect_tools().await;
        self.engine.ask_models();
    }

    async fn models(&self, agent: Agent) -> Models {
        until(|| self.engine.models()[agent].clone(), |models| models.own.is_some()).await
    }

    /// Lo que ha recibido una IA: argumentos y mensajes.
    fn log(&self, who: &str) -> String {
        fs::read_to_string(self.dir.join(format!("{who}.log"))).unwrap()
    }
}

/// Una IA local que contesta siempre lo mismo. Con ella, un sitio donde queda lo que le preguntan.
fn local_ai(answer: &str) -> (Local, Arc<Mutex<String>>) {
    local_sequence(&[answer])
}

fn local_sequence(answers: &[&str]) -> (Local, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(String::new()));
    let log = asked.clone();
    let messages: Vec<_> = answers.iter().map(|answer| serde_json::json!(answer)).collect();
    std::thread::spawn(move || {
        for (stream, message) in
            listener.incoming().zip(messages.iter().chain(std::iter::repeat(messages.last().unwrap())))
        {
            let mut stream = BufReader::new(stream.unwrap());
            let (mut head, mut length) = (String::new(), 0);
            while stream.read_line(&mut head).unwrap() > 2 {
                let last = head.lines().last().unwrap_or_default().to_lowercase();
                length = last.strip_prefix("content-length: ").map_or(length, |n| n.parse().unwrap());
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let known = !String::from_utf8_lossy(&body).contains("reasoning_effort");
            let (status, answer) = match head.starts_with("GET /v1/models ") {
                true => (200, r#"{"data":[{"id":"pequeña:14b"},{"id":"nomic-embed-text"}]}"#.to_owned()),
                // Hay programas que no conocen todas las opciones.
                false if !known => (400, r#"{"error":"unknown option"}"#.to_owned()),
                false => (200, format!(r#"{{"choices":[{{"message":{{"content":{message}}}}}]}}"#)),
            };
            log.lock().unwrap().push_str(&String::from_utf8_lossy(&body));
            let length = answer.len();
            let head =
                format!("HTTP/1.1 {status} X\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n");
            stream.get_mut().write_all((head + &answer).as_bytes()).unwrap();
        }
    });
    (Local { url, model: "pequeña:14b".into() }, asked)
}

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ia-de-prueba.sh");

/// Pone la IA de mentira en una carpeta, con el nombre que le toque.
#[cfg(unix)]
fn install(dir: &Path, name: &str) -> PathBuf {
    std::os::unix::fs::symlink(FAKE, dir.join(name)).unwrap();
    dir.join(name)
}

/// En Windows va como lo que instala npm: un `.cmd` que lanza el programa de verdad.
#[cfg(windows)]
fn install(dir: &Path, name: &str) -> PathBuf {
    let git = Command::new("git").arg("--exec-path").output().unwrap();
    let git = PathBuf::from(String::from_utf8(git.stdout).unwrap().trim());
    let bash = git.ancestors().nth(3).unwrap().join("bin/bash.exe");
    let (script, cmd) = (dir.join(name), dir.join(format!("{name}.cmd")));
    fs::copy(FAKE, &script).unwrap();
    let script = script.display().to_string().replace('\\', "/");
    fs::write(&cmd, format!("@\"{}\" \"{script}\" %*\r\n", bash.display())).unwrap();
    cmd
}

/// Si el proceso que apuntó la IA en `pid` sigue en marcha. Le da un momento para acabar.
fn is_alive(dir: &Path) -> bool {
    let pid = fs::read_to_string(dir.join("pid")).unwrap();
    let running = || {
        let mut list = Command::new(if cfg!(windows) { "tasklist" } else { "ps" });
        if cfg!(windows) {
            list.args(["/NH", "/FI", &format!("PID eq {}", pid.trim())]);
        } else {
            list.args(["-o", "stat=", "-p", pid.trim()]);
        }
        let list = String::from_utf8_lossy(&list.output().unwrap().stdout).trim().to_owned();
        // Z: ya ha muerto, falta que el sistema lo apunte.
        if cfg!(windows) { list.contains(pid.trim()) } else { !list.is_empty() && !list.starts_with('Z') }
    };
    (0..20).all(|_| {
        std::thread::sleep(Duration::from_millis(50));
        running()
    })
}

fn files(job: &Job, agent: Agent) -> Vec<&str> {
    job.info.lanes[agent].changes.iter().map(|file| file.path.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn reparte_trabajan_a_la_vez_y_se_junta_todo() {
    let scene = Scene::new().await;
    let (id, plan) = scene.split(PAIR, "Una tienda con IVA").await;
    assert_eq!(plan.tasks.len(), 2);

    // Cada una espera a la otra: si fueran por turnos, esto no acabaría nunca.
    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Claude), ["portada.html"]);
    assert_eq!(files(&job, Agent::Gpt), ["iva.js"]);
    assert!(!scene.project.join("portada.html").exists(), "nada llega al proyecto sin permiso");
    assert!(scene.log("gpt").contains("De esto se encarga Claude; no lo hagas tú:\n- Portada"));

    for agent in [Agent::Claude, Agent::Gpt] {
        assert!(matches!(scene.engine.apply(&id, agent).await.unwrap(), Apply::Done { .. }));
    }
    assert_eq!(fs::read_to_string(scene.project.join("portada.html")).unwrap(), "portada\n");
    assert_eq!(fs::read_to_string(scene.project.join("iva.js")).unwrap(), "iva\n");

    // Deshacer solo una de las dos entregas.
    let job = scene.engine.job(&id).unwrap();
    let applied = |e: &&Entry| matches!(e.content, Content::Applied { .. });
    let first = job.entries.iter().find(applied).unwrap();
    assert_eq!(first.lane, Some(Agent::Claude));
    scene.engine.undo(&id, first.id).await.unwrap();
    assert!(!scene.project.join("portada.html").exists() && scene.project.join("iva.js").exists());

    scene.engine.remove(&id).await.unwrap();
    assert!(!scene.dir.join("datos/encargos").join(&id).exists());
    assert_eq!(fs::read_dir(scene.dir.join("datos/espejos")).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn con_tres_elegidas_dice_si_basta_con_una_y_se_le_puede_llevar_la_contraria() {
    let scene = Scene::new().await;
    let (id, plan) = scene.split(THREE, "Una cosa pequeña").await;
    assert_eq!((plan.tasks.len(), plan.team.as_slice(), plan.summary.as_str()), (1, THREE, "Con una basta."));
    assert!(scene.log("claude").contains("entre tres asistentes"));

    scene.engine.use_all(&id).unwrap();
    let plan = scene.wait(&id, |job| job.info.plan.is_some()).await.info.plan.unwrap();
    assert_eq!(plan.tasks.iter().map(|task| task.agent).collect::<Vec<_>>(), THREE);

    // Cada una espera a las otras dos: tienen que estar las tres a la vez.
    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    let made = [(Agent::Claude, "portada.html"), (Agent::Gpt, "iva.js"), (Agent::Kimi, "fotos.html")];
    for (agent, file) in made {
        assert_eq!(files(&job, agent), [file]);
        assert!(matches!(scene.engine.apply(&id, agent).await.unwrap(), Apply::Done { .. }));
        assert!(scene.project.join(file).exists());
    }
    assert!(scene.log("kimi").contains("no lo hagas tú:\n- Portada (Claude)\n- IVA (GPT)"));
    assert!(!scene.dir.join("grok.log").exists(), "a quien no se ha elegido no se le dice nada");
}

#[tokio::test(flavor = "multi_thread")]
async fn si_basta_con_una_las_demas_ni_se_enteran() {
    let scene = Scene::new().await;
    let (id, plan) = scene.split(THREE, "Una cosa pequeña").await;
    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Gpt), ["color.css"]);
    assert_eq!(job.info.lanes[Agent::Kimi].status, Status::Idle);
    assert!(!scene.log("gpt").contains("equipo"));
}

#[tokio::test(flavor = "multi_thread")]
async fn las_seis_a_la_vez() {
    let scene = Scene::new().await;
    let order = |agent: Agent| format!("{0}: juntas 6; echo {0} > {0}.txt", agent.id());
    let text = Agent::CLI.map(order).join("\n");
    let id = scene.send(None, &Agent::CLI, &text);
    let job = scene.idle(&id).await;
    for agent in Agent::CLI {
        let file = format!("{}.txt", agent.id());
        assert_eq!(files(&job, agent), [file.as_str()]);
        assert!(matches!(scene.engine.apply(&id, agent).await.unwrap(), Apply::Done { .. }));
        assert!(scene.project.join(file).exists());
    }
    assert!(
        scene.log("grok").contains("Claude, GPT, Gemini, Kimi y Mistral han recibido este mismo mensaje")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn varias_revisan_a_la_vez_y_cada_revision_vuelve_a_su_autora() {
    let scene = Scene::new().await;
    let text = "claude: echo menu > menu.js\ngrok: juntas 2; acaba 'Falta el enlace.'\n\
                kimi: juntas 2; acaba 'Sobra un punto.'";
    let id = scene.send(None, CLAUDE, text);
    scene.idle(&id).await;
    scene.engine.review(&id, Agent::Claude, Agent::Grok).unwrap();
    scene.engine.review(&id, Agent::Claude, Agent::Kimi).unwrap();
    assert!(scene.engine.fix(&id, 1).is_err(), "eso no es una revisión");
    let job = scene.idle(&id).await;
    let review = Content::Review { text: "Sobra un punto.".into(), author: Agent::Claude };
    let review = job.entries.iter().find(|entry| entry.content == review).unwrap();
    assert_eq!(review.lane, Some(Agent::Kimi));
    scene.engine.fix(&id, review.id).unwrap();
    scene.idle(&id).await;
    assert!(scene.log("claude").contains("Kimi ha revisado tu trabajo y dice esto:"));
}

#[tokio::test(flavor = "multi_thread")]
async fn si_el_programa_ha_olvidado_la_conversacion_empieza_otra() {
    for (agent, name) in [(Agent::Kimi, "kimi"), (Agent::Claude, "claude"), (Agent::Gpt, "gpt")] {
        let scene = Scene::new().await;
        let id = scene.send(None, &[agent], &format!("{name}: echo a > a.txt"));
        scene.idle(&id).await;
        fs::write(scene.dir.join("olvida"), "").unwrap();
        scene.send(Some(&id), &[agent], &format!("Sigue\n{name}: echo b > b.txt"));
        let job = scene.idle(&id).await;
        let done = (job.info.lanes[agent].status, files(&job, agent));
        assert_eq!(done, (Status::Done, vec!["a.txt", "b.txt"]), "{name}");
        let told =
            |e: &Entry| matches!(&e.content, Content::Notice { text } if text.contains("ya no recuerda"));
        assert_eq!(job.entries.iter().filter(|entry| told(entry)).count(), 1);
        let log = scene.log(name);
        assert!(
            log.rsplit_once("== ").unwrap().1.contains("Trabajas en una copia"),
            "se le vuelve a explicar"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn si_quien_reparte_no_puede_reparte_otra() {
    let scene = Scene::new().await;
    fs::write(scene.dir.join("sin-reparto"), "").unwrap();
    let id = scene.engine.send(&scene.project, None, THREE, true, "Una tienda").unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(job.info.lanes.claude.failure.as_ref().unwrap().kind, FailureKind::UsageLimit);
    scene.engine.retry(&id, Agent::Claude, Some(Agent::Kimi)).unwrap();
    scene.idle(&id).await;
    let asked = scene.log("kimi");
    assert!(asked.contains("entre dos asistentes") && !asked.contains("(`claude`)"), "sin contar con Claude");
}

#[tokio::test(flavor = "multi_thread")]
async fn un_reparto_que_empieza_solo_no_pisa_a_quien_esta_con_otra_cosa() {
    let scene = Scene::new().await;
    let settings = Settings { confirm_plan: false, ..scene.engine.settings() };
    scene.engine.save_settings(settings).unwrap();
    let (slow, busy) = (scene.dir.join("reparto-lento"), scene.dir.join("ocupada"));
    fs::write(&slow, "").unwrap();
    fs::write(&busy, "").unwrap();
    let id = scene.engine.send(&scene.project, None, PAIR, true, "Una tienda con IVA").unwrap();
    // Mientras Claude lo prepara, el usuario le pide otra cosa a GPT.
    let own = "gpt: while [ -e \"$here/ocupada\" ]; do sleep 0.02; done; echo x > suyo.txt";
    scene.send(Some(&id), &[Agent::Gpt], own);
    fs::remove_file(slow).unwrap();
    let job = scene.wait(&id, |job| job.info.lanes.claude.status == Status::Done).await;
    let plan = job.info.plan.expect("se queda a la espera");
    fs::remove_file(busy).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Gpt), ["suyo.txt"]);

    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Gpt), ["iva.js", "suyo.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn la_ia_local_ahorra_uso_cuando_basta_con_una() {
    let scene = Scene::new().await;
    let answer = r#"{"parts":["color"],"split":false,"who":"gpt","why":"Es un cambio pequeño."}"#;
    let (local, asked) = local_ai(answer);
    assert_eq!(local::models(Some(&local.url)).await, std::slice::from_ref(&local));
    scene.set_local(local);
    let (id, plan) = scene.split(THREE, "Cambia el color\ngpt: echo x > color.css").await;
    assert_eq!((plan.summary.as_str(), plan.by, plan.tasks.len()), ("Es un cambio pequeño.", None, 1));
    let asked = asked.lock().unwrap().clone();
    assert!(asked.contains("Cambia el color") && asked.contains("LEEME.md") && asked.contains("(`kimi`)"));
    let job = scene.engine.job(&id).unwrap();
    assert_eq!(job.info.lanes.claude.status, Status::Idle);
    assert!(!scene.dir.join("claude.log").exists(), "no se ha gastado uso de nadie");

    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Gpt), ["color.css"]);
    assert!(scene.log("gpt").contains("\n\nCambia el color\n"), "le llega el encargo tal cual");
}

#[tokio::test(flavor = "multi_thread")]
async fn si_la_ia_local_no_ayuda_reparte_la_de_siempre() {
    let scene = Scene::new().await;
    let split = r#"{"parts":["a","b"],"split":true,"who":"gpt","why":"Hay dos partes grandes."}"#;
    let gone = Local { url: "127.0.0.1:1".into(), model: "x".into() };
    for (local, told) in [
        (local_ai(split).0, "Tu IA local ve trabajo para varias: Hay dos partes grandes."),
        (local_ai("No sé").0, "Tu IA local no ha contestado lo que se le pedía: lo decide Claude."),
        (gone, "Tu IA local no contesta en http://127.0.0.1:1: lo decide Claude."),
    ] {
        scene.set_local(local);
        let (id, plan) = scene.split(THREE, "Una tienda").await;
        assert_eq!((plan.by, plan.tasks.len()), (Some(Agent::Claude), 2));
        let notice = Content::Notice { text: told.into() };
        let job = scene.engine.job(&id).unwrap();
        assert!(job.entries.iter().any(|entry| entry.content == notice), "{:#?}", job.entries);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_las_que_no_se_usan_no_se_les_pregunta_nada() {
    let scene = Scene::new().await;
    let asked = |who: &str| fs::read_to_string(scene.dir.join(format!("{who}.llamadas"))).unwrap_or_default();
    assert!(asked("claude").contains("auth status") && asked("gpt").contains("login status"));
    assert_eq!(["gemini", "grok", "kimi", "mistral"].map(asked), [""; 4]);
    let grok = scene.engine.tools().agents.grok;
    assert_eq!((grok.state, grok.program.is_some()), (ToolState::Unchecked, true), "pero se sabe que está");

    let mut settings = scene.engine.settings();
    settings.team = vec![Agent::Grok, Agent::Claude, Agent::Grok];
    scene.engine.save_settings(settings).unwrap();
    assert_eq!(scene.engine.settings().team, [Agent::Claude, Agent::Grok]);
    scene.engine.detect_tools().await;
    assert_eq!(scene.engine.tools().agents.grok.state, ToolState::LoggedOut);
}

#[tokio::test(flavor = "multi_thread")]
async fn se_sabe_con_que_modelo_trabaja_cada_una_y_se_le_puede_poner_otro() {
    let scene = Scene::new().await;
    scene.set_team(THREE, |_| {}).await;
    let mut found = vec![];
    for agent in THREE {
        let models = scene.models(*agent).await;
        let list = models.list.iter().map(|one| format!("{} {:?} {:?}", one.name, one.effort, one.efforts));
        found.push(format!("{}: {}", models.own.unwrap().id, list.collect::<Vec<_>>().join(", ")));
    }
    let opus = r#"Opus 5.6 Some("medium") ["low", "medium", "high"]"#;
    let haiku = opus.replace("Opus 5.6", "Haiku 5.5");
    let expected = [
        format!("default: {opus}, {haiku}"),
        r#"gpt-6: GPT-6 Some("low") ["low", "high"]"#.into(),
        r#"listo: Listo 1 Some("low") ["low", "high"], Rápido 1 None []"#.into(),
    ];
    assert_eq!(found, expected);
    let told = |event: &Event| matches!(event, Event::Models { agent: Agent::Kimi, .. });
    assert!(scene.events.lock().unwrap().iter().any(told));

    // Sin elegir nada, no se le dice nada a nadie: cada una con lo que tenga puesto.
    let id = scene.send(None, THREE, "Hola");
    scene.idle(&id).await;
    assert!(!scene.log("claude").contains("--model") && !scene.log("claude").contains("--effort"));
    assert!(!scene.log("gpt").contains("--model") && !scene.log("gpt").contains("effort"));
    assert!(scene.log("kimi").contains("modelo=listo razona=low"));

    let choose = |model: Option<&str>, effort: Option<&str>| {
        let (model, effort) = (model.map(String::from), effort.map(String::from));
        move |settings: &mut Settings| {
            for agent in THREE {
                let chosen = &mut settings.agents[*agent];
                chosen.model = model.clone().map(|model| match agent {
                    Agent::Claude => "haiku".into(),
                    Agent::Gpt => "gpt-6".into(),
                    _ => model,
                });
                chosen.effort = effort.clone();
            }
        }
    };
    scene.set_team(THREE, choose(Some("listo"), Some("high"))).await;
    scene.send(Some(&id), THREE, "Con otro");
    scene.idle(&id).await;
    assert!(scene.log("claude").contains("--model=haiku --effort=high"), "{}", scene.log("claude"));
    assert!(scene.log("gpt").contains("--model=gpt-6 --config model_reasoning_effort=high"));
    assert!(scene.log("kimi").contains("modelo=listo razona=high"), "{}", scene.log("kimi"));

    // Los programas recuerdan lo último que se les puso: para volver a lo de siempre, se les dice.
    scene.set_team(THREE, choose(None, None)).await;
    scene.send(Some(&id), THREE, "Como antes");
    scene.idle(&id).await;
    let last = |who: &str| scene.log(who).rsplit_once("== ").unwrap().1.to_owned();
    assert!(last("claude").contains("--model=default --effort=medium"), "{}", last("claude"));
    assert!(last("gpt").contains("--model=gpt-6 --config model_reasoning_effort=low"), "{}", last("gpt"));
    assert!(last("kimi").contains("modelo=listo razona=low"), "{}", last("kimi"));

    // Ya no hace falta preguntarle a Kimi, ni al volver a abrir Unified.
    let asked = |dir: &Path| fs::read_to_string(dir.join("kimi.llamadas")).unwrap().matches("acp").count();
    assert_eq!(asked(&scene.dir), 4, "una vez por los modelos y tres mensajes");
    let known = serde_json::to_value(scene.engine.models()).unwrap();
    let Scene { _temp, engine, dir, .. } = scene;
    engine.shutdown().await;
    drop(engine);
    closed(&dir).await;
    let again = Scene::open(&dir, Arc::default()).await;
    assert_eq!(serde_json::to_value(again.models()).unwrap(), known);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(asked(&dir), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_proyecto_puede_decir_con_que_modelo_trabaja_claude() {
    let scene = Scene::new().await;
    let own = || scene.engine.models().claude.own.clone().map(|own| (own.id, own.effort.unwrap()));
    let open = async |project: &Path, expected: (&str, &str)| {
        scene.engine.open_project(project).unwrap();
        let expected = Some((expected.0.to_owned(), expected.1.to_owned()));
        until(own, |own| *own == expected).await;
    };
    let other = scene.dir.join("otro proyecto");
    fs::create_dir_all(other.join(".claude")).unwrap();
    fs::write(other.join(".claude/settings.json"), "{}").unwrap();
    open(&scene.project, ("default", "medium")).await;
    open(&other, ("haiku", "high")).await;
    open(&scene.project, ("default", "medium")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn si_ahora_usa_otro_modelo_se_sabe_al_empezar_un_encargo() {
    let scene = Scene::new().await;
    scene.set_team(&[Agent::Kimi], |_| {}).await;
    assert_eq!(scene.models(Agent::Kimi).await.own.unwrap().id, "listo");
    fs::write(scene.dir.join("kimi-renovado"), "").unwrap();
    let id = scene.send(None, &[Agent::Kimi], "Hola");
    scene.idle(&id).await;
    assert_eq!(scene.engine.models().kimi.own.unwrap().id, "nuevo");
}

#[tokio::test(flavor = "multi_thread")]
async fn si_su_modelo_ya_no_existe_basta_con_reintentar() {
    let scene = Scene::new().await;
    scene.set_team(&[Agent::Kimi], |_| {}).await;
    assert_eq!(scene.models(Agent::Kimi).await.own.unwrap().id, "listo");
    let id = scene.send(None, &[Agent::Kimi], "Hola");
    scene.idle(&id).await;

    fs::write(scene.dir.join("kimi-renovado"), "").unwrap();
    scene.send(Some(&id), &[Agent::Kimi], "Sigue");
    let failure = scene.idle(&id).await.info.lanes.kimi.failure.unwrap();
    assert_eq!(failure.message, "Kimi no tiene el modelo «listo». Puedes poner: nuevo, rapido.");
    until(|| scene.engine.models().kimi.own.unwrap().id, |id| id == "nuevo").await;
    scene.engine.retry(&id, Agent::Kimi, None).unwrap();
    assert_eq!(scene.idle(&id).await.info.lanes.kimi.status, Status::Done);
    assert!(scene.log("kimi").contains("modelo=nuevo"));
}

/// No hay otra manera de saber si Mistral tiene la sesión iniciada.
#[tokio::test(flavor = "multi_thread")]
async fn al_preguntar_por_sus_modelos_se_sabe_si_mistral_ha_entrado() {
    let scene = Scene::new().await;
    let state = || scene.engine.tools().agents.mistral.state;
    let wait = async |wanted: ToolState| {
        until(state, |state| *state == wanted).await;
    };
    let out = scene.dir.join("mistral-sin-sesion");
    fs::write(&out, "").unwrap();
    scene.set_team(&[Agent::Claude, Agent::Mistral], |_| {}).await;
    wait(ToolState::LoggedOut).await;
    let told = |event: &Event| matches!(event, Event::Tool { agent: Agent::Mistral, tool } if tool.state == ToolState::LoggedOut);
    assert!(scene.events.lock().unwrap().iter().any(told));

    // Se vuelve a mirar cada vez que el usuario vuelve a la ventana, sin decir entretanto otra cosa.
    assert_eq!(scene.engine.detect_tools().await.agents.mistral.state, ToolState::LoggedOut);
    fs::remove_file(&out).unwrap();
    scene.engine.ask_models();
    wait(ToolState::Ready).await;
    assert_eq!(scene.engine.detect_tools().await.agents.mistral.state, ToolState::Ready);

    // Si se queda sin ella más tarde, se sabe al usarla.
    fs::write(&out, "").unwrap();
    let id = scene.send(None, &[Agent::Mistral], "Hola");
    let job = scene.idle(&id).await;
    assert_eq!(job.info.lanes.mistral.failure.unwrap().kind, FailureKind::LoggedOut);
    assert_eq!(state(), ToolState::LoggedOut);
}

#[tokio::test(flavor = "multi_thread")]
async fn parar_mata_tambien_lo_que_haya_lanzado_y_guarda_lo_hecho() {
    let scene = Scene::new().await;
    let id = scene.send(
        None,
        CLAUDE,
        "claude: echo a medias > a.txt; sleep 300 & apunta $!; touch \"$here/ya\"; wait",
    );
    scene.wait(&id, |_| scene.dir.join("ya").exists()).await;
    scene.engine.stop(&id, Some(Agent::Claude));
    let job = scene.idle(&id).await;
    assert_eq!(job.info.lanes.claude.failure.as_ref().unwrap().kind, FailureKind::Stopped);
    assert_eq!(files(&job, Agent::Claude), ["a.txt"]);
    assert!(!is_alive(&scene.dir));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_deja_servidores_olvidados() {
    let scene = Scene::new().await;
    let forget = "claude: sleep 300 > /dev/null 2>&1 & apunta $!";
    scene.idle(&scene.send(None, CLAUDE, forget)).await;
    assert!(!is_alive(&scene.dir));
}

/// Un Unified aparte, para poder matarlo: lo lanza la prueba de abajo.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "no es una prueba por sí sola"]
async fn unified_que_muere_de_golpe() {
    let Some(dir) = std::env::var_os("UNIFIED_QUE_MUERE") else { return };
    let scene = Scene::at(Path::new(&dir)).await;
    scene.send(None, CLAUDE, "claude: sleep 300 & apunta $!; touch \"$here/ya\"; wait");
    tokio::time::sleep(Duration::from_secs(60)).await;
}

#[test]
fn si_unified_muere_de_golpe_la_ia_no_sigue_sola() {
    let temp = tempfile::tempdir().unwrap();
    let mut unified = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "unified_que_muere_de_golpe"])
        .env("UNIFIED_QUE_MUERE", temp.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let started = (0..600).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        temp.path().join("ya").exists()
    });
    unified.kill().unwrap();
    unified.wait().unwrap();
    assert!(started, "no ha llegado a empezar");
    assert!(!is_alive(temp.path()));
}

#[tokio::test(flavor = "multi_thread")]
async fn si_una_se_queda_sin_uso_sigue_la_otra() {
    let scene = Scene::new().await;
    let id = scene.send(None, CLAUDE, "Haz el menú\nclaude: sin_uso\ngpt: echo menú > menu.js");
    let job = scene.idle(&id).await;
    assert_eq!(job.info.lanes.claude.failure.as_ref().unwrap().kind, FailureKind::UsageLimit);

    scene.engine.retry(&id, Agent::Claude, Some(Agent::Gpt)).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!((job.info.lanes.claude.status, job.info.lanes.gpt.status), (Status::Idle, Status::Done));
    assert_eq!(files(&job, Agent::Gpt), ["menu.js"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn una_revisa_a_la_otra_y_le_pasa_lo_que_encuentra() {
    let scene = Scene::new().await;
    let id = scene.send(
        None,
        CLAUDE,
        "Haz el menú\nclaude: echo menu > menu.js\n\
         gpt: carpeta > \"$here/donde\"; while [ ! -e \"$here/sigue\" ]; do sleep 0.02; done; acaba 'Falta el enlace.'",
    );
    scene.idle(&id).await;
    scene.engine.review(&id, Agent::Claude, Agent::Gpt).unwrap();
    scene.wait(&id, |_| scene.dir.join("donde").exists()).await;
    let busy = scene.engine.send(&scene.project, Some(&id), CLAUDE, false, "Otra cosa");
    assert!(busy.unwrap_err().to_string().contains("GPT está revisando"), "no se le cambia el suelo");
    fs::write(scene.dir.join("sigue"), "").unwrap();
    let job = scene.idle(&id).await;

    let copy = &job.info.lanes.claude.workspace.as_ref().unwrap().dir;
    assert_eq!(Path::new(fs::read_to_string(scene.dir.join("donde")).unwrap().trim()), copy);
    assert!(scene.log("gpt").contains("--sandbox read-only"), "revisa sin poder tocar nada");
    let review = Content::Review { text: "Falta el enlace.".into(), author: Agent::Claude };
    let review = job.entries.iter().find(|e| e.lane == Some(Agent::Gpt) && e.content == review).unwrap();

    scene.engine.fix(&id, review.id).unwrap();
    scene.idle(&id).await;
    let log = scene.log("claude");
    let (_, second) = log.rsplit_once("== ").unwrap();
    assert!(second.contains("--resume sesion-claude"), "sigue en la misma conversación");
    assert!(second.contains("<revision>\nFalta el enlace.\n</revision>"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_una_se_entera_de_lo_que_ha_hecho_la_otra() {
    let scene = Scene::new().await;
    let id = scene.send(None, CLAUDE, "claude: echo a > a.txt");
    scene.idle(&id).await;
    scene.engine.apply(&id, Agent::Claude).await.unwrap();
    scene.send(Some(&id), GPT, "gpt: cat a.txt > visto.txt");
    let job = scene.idle(&id).await;
    assert!(scene.log("gpt").contains("Hecho por claude.\n</informe>\nSus cambios ya están en tu copia."));
    assert_eq!(files(&job, Agent::Gpt), ["visto.txt"], "lo de Claude no cuenta como suyo");

    scene.send(Some(&id), GPT, "¿Seguro?");
    scene.idle(&id).await;
    let log = scene.log("gpt");
    assert!(log.ends_with("resume sesion-gpt -\n¿Seguro?\n"), "no se le repite: {log}");
}

#[tokio::test(flavor = "multi_thread")]
async fn de_dos_versiones_se_elige_una_y_se_descarta_la_otra() {
    let scene = Scene::new().await;
    let id = scene.send(None, PAIR, "claude: echo uno > menu.js\ngpt: echo dos > menu.js; echo x > resto.js");
    scene.idle(&id).await;
    scene.engine.apply(&id, Agent::Claude).await.unwrap();
    let clash = scene.engine.apply(&id, Agent::Gpt).await.unwrap();
    assert_eq!(clash, Apply::Conflicts { files: vec!["menu.js".into()] });

    scene.engine.discard(&id, Agent::Gpt).await.unwrap();
    let job = scene.engine.job(&id).unwrap();
    assert!(files(&job, Agent::Gpt).is_empty());
    let copy = &job.info.lanes.gpt.workspace.as_ref().unwrap().dir;
    assert_eq!(fs::read_to_string(copy.join("menu.js")).unwrap(), "uno\n");
    assert!(!copy.join("resto.js").exists());

    for (message, told) in [("¿Qué tal?", true), ("¿Y ahora?", false)] {
        scene.send(Some(&id), GPT, message);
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
    let id = scene.send(None, CLAUDE, "claude: echo a > a.txt");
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
    let id = scene.send(None, CLAUDE, "claude: echo a > a.txt");
    let job = scene.idle(&id).await;
    let copy = job.info.lanes.claude.workspace.unwrap().dir;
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
    let id = scene.send(None, PAIR, text);
    scene.wait(&id, |job| job.info.lanes.gpt.status == Status::Done && scene.dir.join("ya").exists()).await;

    // El encargo tal como estaba en el disco: es lo que quedaría si se fuera la luz ahora.
    let file = scene.dir.join("datos/encargos").join(&id).join("encargo.json");
    let saved = fs::read(&file).unwrap();
    let Scene { _temp, engine, dir, project, .. } = scene;
    engine.shutdown().await;
    assert_eq!(engine.working(), 0);
    drop(engine);
    fs::write(&file, saved).unwrap();
    closed(&dir).await;

    let again = Scene::open(&dir, Arc::default()).await;
    let job = again.job(&id).unwrap();
    assert_eq!(again.jobs(&project).len(), 1);
    let failure = job.info.lanes.claude.failure.clone().unwrap();
    assert_eq!(failure.kind, FailureKind::Stopped);
    assert_eq!(job.entries.last().unwrap().content, Content::Failure(failure), "y se explica");
    assert_eq!(job.info.lanes.claude.session.as_deref(), Some("sesion-claude"), "podrá seguir donde estaba");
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
    let id = scene.send(None, PAIR, "claude: echo a > a.txt\ngpt: echo b > b.txt");
    let job = scene.idle(&id).await;
    let mut shown = std::collections::BTreeMap::new();
    let mut info = None;
    for event in scene.events.lock().unwrap().iter() {
        match event {
            Event::Entry { entry, .. } => drop(shown.insert(entry.id, serde_json::to_value(entry).unwrap())),
            Event::Job { job } => info = Some(serde_json::to_value(job).unwrap()),
            Event::Models { .. } | Event::Tool { .. } => {}
            Event::Removed { .. } => unreachable!(),
        }
    }
    let saved: Vec<_> = job.entries.iter().map(|entry| serde_json::to_value(entry).unwrap()).collect();
    assert_eq!(shown.into_values().collect::<Vec<_>>(), saved);
    assert_eq!(info, Some(serde_json::to_value(&job.info).unwrap()));
}

#[tokio::test(flavor = "multi_thread")]
async fn local_trabaja_en_su_copia_sin_programa() {
    let scene = Scene::new().await;
    let (local, asked) = local_ai(r#"{"message":"Hecho","files":{"nota.txt":"hola"}}"#);
    scene
        .set_team(&[Agent::Local1], |settings| {
            let config = &mut settings.agents.local1;
            config.model = Some(local.model.clone());
            config.endpoint = Some(local.url.clone());
        })
        .await;
    let id = scene.send(None, &[Agent::Local1], "Crea nota.txt");
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Local1), ["nota.txt"]);
    assert!(!scene.project.join("nota.txt").exists());
    assert!(asked.lock().unwrap().contains("LEEME.md"));
    scene.engine.apply(&id, Agent::Local1).await.unwrap();
    assert_eq!(fs::read_to_string(scene.project.join("nota.txt")).unwrap(), "hola");
}

#[tokio::test(flavor = "multi_thread")]
async fn local_lee_antes_de_editar() {
    let scene = Scene::new().await;
    let (local, asked) = local_sequence(&[
        r#"{"read":["LEEME.md"]}"#,
        r#"{"message":"Editado","files":{"LEEME.md":"Nuevo"}}"#,
    ]);
    scene
        .set_team(&[Agent::Local2], |settings| {
            let config = &mut settings.agents.local2;
            config.model = Some(local.model.clone());
            config.endpoint = Some(local.url.clone());
        })
        .await;
    let id = scene.send(None, &[Agent::Local2], "Cambia el título");
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, Agent::Local2), ["LEEME.md"]);
    assert!(asked.lock().unwrap().contains("# Tienda"));
    assert_eq!(fs::read_to_string(scene.project.join("LEEME.md")).unwrap(), "# Tienda\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn los_cli_interactivos_reutilizan_la_sesion_y_reemplazan_el_anticipo() {
    let scene = Scene::new().await;
    fs::write(scene.dir.join("interactivo"), "").unwrap();
    scene.engine.detect_tools().await;
    scene.models(Agent::Gpt).await;
    scene.models(Agent::Claude).await;
    let id = scene.send(None, PAIR, "Saluda");
    scene.idle(&id).await;
    scene.send(Some(&id), PAIR, "Otra vez");
    let job = scene.idle(&id).await;
    for &agent in PAIR {
        let starts = fs::read_to_string(scene.dir.join(format!("{}.starts", agent.id()))).unwrap();
        assert_eq!(starts.lines().count(), 1);
        let messages: Vec<_> = job
            .entries
            .iter()
            .filter_map(|entry| match &entry.content {
                Content::Message { text } if entry.lane == Some(agent) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(messages, ["Hola", "Hola"]);
        let events = scene.events.lock().unwrap();
        assert!(events.iter().any(|e|matches!(e,Event::Entry{entry,..} if entry.lane==Some(agent) && matches!(&entry.content,Content::Message{text} if text=="Ho"))));
        assert!(!events.iter().any(|e|matches!(e,Event::Entry{entry,..} if matches!(&entry.content,Content::Message{text} if text.contains("Otra sesión")))));
    }
    fs::write(scene.dir.join("corte"), "").unwrap();
    scene.send(Some(&id), GPT, "No repetir");
    let job = scene.idle(&id).await;
    assert_eq!(job.info.lanes.gpt.status, Status::Failed);
    assert_eq!(fs::read_to_string(scene.dir.join("gpt.turns")).unwrap().lines().count(), 3);
    assert!(!fs::read_to_string(scene.dir.join("gpt.log")).unwrap_or_default().contains("No repetir"));
    scene.engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn local_adicional_pide_permiso_y_conserva_su_historial() {
    let scene = Scene::new().await;
    let a = Agent::Local(27);
    let (local, asked) =
        local_sequence(&[r#"{"command":["git","--version"]}"#, r#"{"message":"Verificado"}"#]);
    scene
        .set_team(&[a], |s| {
            s.agents[a].model = Some(local.model.clone());
            s.agents[a].endpoint = Some(local.url.clone());
        })
        .await;
    let (settings, _) = Settings::load(&scene.dir.join("datos/ajustes.json")).unwrap();
    assert_eq!(settings.team, [a]);
    assert_eq!(settings.agents[a].model.as_ref(), Some(&local.model));
    scene.engine.set_command_approval(Box::new(|question, send| {
        assert!(question.args.contains(r#"["git","--version"]"#));
        send.send(true).unwrap();
    }));
    let id = scene.send(None, &[a], "Comprueba git");
    let job = scene.idle(&id).await;
    assert_eq!(job.info.lanes[a].status, Status::Done);
    assert!(asked.lock().unwrap().contains("git version"));
    let saved: Job = serde_json::from_slice(&serde_json::to_vec(&job).unwrap()).unwrap();
    assert_eq!(saved.info.lanes[a].status, Status::Done);
    assert_eq!(saved.info.lanes.local1.status, Status::Idle);
    assert_eq!(saved.info.lanes.iter().count(), 9);
}

#[tokio::test(flavor = "multi_thread")]
async fn local_no_ejecuta_sin_permiso() {
    let scene = Scene::new().await;
    let (local, asked) =
        local_sequence(&[r#"{"command":["git","--version"]}"#, r#"{"message":"Cancelado"}"#]);
    scene
        .set_team(&[Agent::Local1], |s| {
            s.agents.local1.model = Some(local.model.clone());
            s.agents.local1.endpoint = Some(local.url.clone());
        })
        .await;
    let id = scene.send(None, &[Agent::Local1], "Comprueba git");
    let job = scene.idle(&id).await;
    assert_eq!(job.info.lanes.local1.status, Status::Done);
    let log = asked.lock().unwrap();
    assert!(log.contains("no autorizó"));
    assert!(!log.contains("git version"));
}

#[tokio::test(flavor = "multi_thread")]
async fn local_corrige_la_lista_de_archivos_antes_de_escribir() {
    let scene = Scene::new().await;
    let a = Agent::Local(3);
    let (local, asked) = local_sequence(&[
        r#"{"message":"Hecho","files":["saludo.txt"]}"#,
        r#"{"message":"Ya está","files":{"saludo.txt":"Hola"}}"#,
    ]);
    scene
        .set_team(&[a], |s| {
            s.agents[a].model = Some(local.model.clone());
            s.agents[a].endpoint = Some(local.url.clone());
        })
        .await;
    let id = scene.send(None, &[a], "Crea saludo.txt");
    let job = scene.idle(&id).await;
    assert_eq!(files(&job, a), ["saludo.txt"]);
    assert!(asked.lock().unwrap().contains("No se escribió nada"));
    assert!(!scene.project.join("saludo.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn ensayo_conflicto_y_entrega_conjunta_con_un_solo_deshacer() {
    use Agent::*;
    let scene = Scene::new().await;
    let id = scene.send(None, THREE, "claude: echo 1 > envio\ngpt: echo 2 > envio\nkimi: echo 3 > vista");
    scene.idle(&id).await;
    let trial = scene.engine.trial(&id, THREE).await.unwrap();
    assert_eq!(trial.conflicts, ["envio"]);
    assert!(scene.engine.deliver(&id, trial.stamp).await.is_err());
    assert!(!scene.project.join("envio").exists() && !scene.project.join("vista").exists());

    let trial = scene.engine.trial(&id, &[Gpt, Kimi]).await.unwrap();
    assert_eq!(trial.files.len(), 2);
    fs::write(scene.project.join("local"), "mío").unwrap();
    assert!(scene.engine.deliver(&id, trial.stamp).await.is_err());
    let trial = scene.engine.trial(&id, &[Gpt, Kimi]).await.unwrap();
    let job = scene.engine.job(&id).unwrap();
    let copy = &job.info.lanes.gpt.workspace.as_ref().unwrap().dir;
    fs::write(copy.join("envio"), "edición").unwrap();
    assert!(scene.engine.deliver(&id, trial.stamp).await.is_err());
    assert!(!scene.project.join("vista").exists());
    let trial = scene.engine.trial(&id, &[Gpt, Kimi]).await.unwrap();
    assert!(matches!(scene.engine.deliver(&id, trial.stamp).await.unwrap(), Apply::Done { .. }));
    assert_eq!(fs::read_to_string(scene.project.join("envio")).unwrap(), "edición");
    let job = scene.engine.job(&id).unwrap();
    assert_eq!(files(&job, Claude), ["envio"]);
    assert!(files(&job, Gpt).is_empty() && files(&job, Kimi).is_empty());
    let entry = job.entries.last().unwrap();
    assert_eq!(entry.participants, [Gpt, Kimi]);
    fs::write(scene.project.join("local"), "otro").unwrap();
    scene.engine.undo(&id, entry.id).await.unwrap();
    assert!(!scene.project.join("vista").exists() && !scene.project.join("envio").exists());
    assert_eq!(fs::read_to_string(scene.project.join("local")).unwrap(), "otro");
    // Se arrepiente: el trabajo de cada una sigue ahí.
    let job = scene.engine.job(&id).unwrap();
    assert_eq!((files(&job, Gpt), files(&job, Kimi)), (vec!["envio"], vec!["vista"]));
    assert!(scene.engine.undo(&id, entry.id).await.is_err(), "ya está deshecha");
    let trial = scene.engine.trial(&id, &[Gpt, Kimi]).await.unwrap();
    assert_eq!(trial.files.len(), 2);
    assert!(matches!(scene.engine.deliver(&id, trial.stamp).await.unwrap(), Apply::Done { .. }));
    assert_eq!(fs::read_to_string(scene.project.join("envio")).unwrap(), "edición");
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_deshecho_se_puede_volver_a_pasar_con_lo_que_vino_despues() {
    let scene = Scene::new().await;
    let id = scene.send(None, CLAUDE, "claude: echo uno > uno");
    scene.idle(&id).await;
    scene.engine.apply(&id, Agent::Claude).await.unwrap();
    let entry = scene.engine.job(&id).unwrap().entries.last().unwrap().id;
    fs::write(scene.project.join("mío"), "del usuario").unwrap();
    scene.send(Some(&id), CLAUDE, "claude: echo dos > dos");
    scene.idle(&id).await;
    scene.engine.undo(&id, entry).await.unwrap();
    assert!(!scene.project.join("uno").exists());
    let job = scene.engine.job(&id).unwrap();
    assert_eq!(files(&job, Agent::Claude), ["dos", "uno"]);
    let copy = job.info.lanes.claude.workspace.unwrap().dir;
    assert!(copy.join("uno").exists() && copy.join("mío").exists());
    assert!(matches!(scene.engine.apply(&id, Agent::Claude).await.unwrap(), Apply::Done { .. }));
    assert!(["uno", "dos", "mío"].iter().all(|file| scene.project.join(file).exists()));
}

fn git(dir: &Path, args: &[&str]) {
    let identity = ["-c", "user.name=t", "-c", "user.email=t@t"];
    assert!(Command::new("git").current_dir(dir).args(identity).args(args).status().unwrap().success());
}

#[tokio::test(flavor = "multi_thread")]
async fn dos_carpetas_del_mismo_repositorio_no_se_estorban() {
    let scene = Scene::new().await;
    let web = scene.project.join("web");
    fs::create_dir(&web).unwrap();
    fs::write(web.join("a.txt"), "a\n").unwrap();
    git(&scene.project, &["init", "-q"]);
    git(&scene.project, &["add", "-A"]);
    git(&scene.project, &["commit", "-qm", "inicial"]);
    let send = |project: &Path, text: &str| scene.engine.send(project, None, PAIR, false, text).unwrap();
    let pairs: Vec<_> = (0..4)
        .map(|_| {
            (
                send(&scene.project, "claude: echo x > raiz\ngpt: true"),
                send(&web, "claude: echo x > b\ngpt: true"),
            )
        })
        .collect();
    for (root, inside) in &pairs {
        for id in [root, inside] {
            let job = scene.idle(id).await;
            assert!(PAIR.iter().all(|a| job.info.lanes[*a].status == Status::Done), "{:#?}", job.entries);
        }
    }
    for (_, inside) in &pairs {
        scene.engine.remove(inside).await.unwrap();
    }
    let root = &pairs[0].0;
    assert_eq!(scene.engine.diff(root, Agent::Claude, None).await.unwrap().len(), 1);
    assert!(matches!(scene.engine.apply(root, Agent::Claude).await.unwrap(), Apply::Done { .. }));
    for (root, _) in &pairs {
        scene.engine.remove(root).await.unwrap();
    }
    assert_eq!(fs::read_dir(scene.dir.join("datos/espejos")).unwrap().count(), 0, "no quedan restos");
}

#[tokio::test(flavor = "multi_thread")]
async fn un_proyecto_que_se_mueve_conserva_sus_encargos() {
    let scene = Scene::new().await;
    git(&scene.project, &["init", "-q"]);
    git(&scene.project, &["add", "-A"]);
    git(&scene.project, &["commit", "-qm", "inicial"]);
    let id = scene.send(None, CLAUDE, "claude: echo uno > uno");
    scene.idle(&id).await;
    let moved = scene.dir.join("otra tienda");
    assert!(scene.engine.relocate(&scene.project, &moved).await.is_err());
    fs::rename(&scene.project, &moved).unwrap();
    assert_eq!(scene.engine.projects(), std::slice::from_ref(&scene.project), "se sigue sabiendo que estaba");
    // Una carpeta que no es la del proyecto.
    let other = scene.dir.join("ajena");
    fs::create_dir(&other).unwrap();
    git(&other, &["init", "-q"]);
    assert!(scene.engine.relocate(&scene.project, &other).await.is_err());
    scene.engine.relocate(&scene.project, &moved).await.unwrap();
    assert_eq!(scene.engine.projects(), std::slice::from_ref(&moved));
    scene.engine.send(&moved, Some(&id), CLAUDE, false, "claude: echo dos > dos").unwrap();
    assert_eq!(files(&scene.idle(&id).await, Agent::Claude), ["dos", "uno"]);
    scene.engine.apply(&id, Agent::Claude).await.unwrap();
    assert!(moved.join("uno").exists() && moved.join("dos").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_este_danado_se_dice_y_lo_demas_se_abre() {
    let scene = Scene::new().await;
    let ids = [scene.send(None, CLAUDE, "Uno"), scene.send(None, CLAUDE, "Dos")];
    for id in &ids {
        scene.idle(id).await;
    }
    scene.engine.rename(&ids[1], "  Otro nombre ").unwrap();
    let file = scene.dir.join("datos/encargos").join(&ids[0]).join("encargo.json");
    drop(scene.engine);
    closed(&scene.dir).await;
    for broken in ["", "[]", "{\"id\":"] {
        fs::write(&file, broken).unwrap();
        let engine = Engine::open(scene.dir.join("datos"), |_| ()).unwrap();
        assert_eq!(
            engine.jobs(&scene.project).iter().map(|job| job.title.as_str()).collect::<Vec<_>>(),
            ["Otro nombre"]
        );
        assert!(engine.warnings()[0].contains(&ids[0]), "{:?}", engine.warnings());
        assert!(file.exists());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn un_fallo_interno_no_la_deja_trabajando_para_siempre() {
    let temp = tempfile::tempdir().unwrap();
    let scene = Scene::at(temp.path()).await;
    let (dir, project) = (scene.dir.clone(), scene.project.clone());
    drop(scene.engine);
    closed(&dir).await;
    // Se rompe la primera vez que ella dice algo.
    let broken = std::sync::atomic::AtomicBool::new(false);
    let engine = Engine::open(dir.join("datos"), move |event| {
        if let Event::Entry { entry, .. } = &event
            && matches!(entry.content, Content::Message { .. })
            && !broken.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            panic!("a propósito");
        }
    })
    .unwrap();
    engine.detect_tools().await;
    let id = engine.send(&project, None, GPT, false, "gpt: echo uno > uno").unwrap();
    until(|| engine.working(), |working| *working == 0).await;
    let job = engine.job(&id).unwrap();
    assert_eq!(job.info.lanes.gpt.status, Status::Failed);
    engine.retry(&id, Agent::Gpt, None).unwrap();
    until(|| engine.working(), |working| *working == 0).await;
    assert_eq!(engine.job(&id).unwrap().info.lanes.gpt.status, Status::Done);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn pruebas_temporales_separadas_cancelables_y_sin_extras() {
    let scene = Scene::new().await;
    fs::write(scene.project.join(".gitignore"), ".env\n").unwrap();
    fs::write(scene.project.join(".env"), "privado").unwrap();
    let id = scene.send(None, CLAUDE, "claude: echo nuevo > cambio");
    scene.idle(&id).await;
    let trial = scene.engine.trial(&id, CLAUDE).await.unwrap();
    let command = "sh -c 'test ! -e .git && test ! -e .env && echo local > temporal && cat cambio'";
    let report = scene.engine.check(&id, trial.stamp.clone(), command, true, false).await.unwrap();
    assert!(!report.passed);
    let report = scene.engine.check(&id, trial.stamp.clone(), command, false, false).await.unwrap();
    assert!(report.passed, "{}", report.output);
    assert_eq!(report.output, "nuevo");
    assert!(!scene.project.join("temporal").exists());
    let check = scene.engine.check(&id, trial.stamp, "sleep 60", false, false);
    let cancel = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        scene.engine.stop_check(&id);
    };
    let (result, ()) = tokio::join!(check, cancel);
    assert!(result.err().unwrap().to_string().contains("cancelada"));
    assert_eq!(scene.engine.working(), 0);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn al_ensayar_se_puede_contar_con_las_dependencias() {
    let scene = Scene::new().await;
    fs::write(scene.project.join(".gitignore"), "node_modules\n.env\n").unwrap();
    fs::write(scene.project.join(".env"), "CLAVE=1").unwrap();
    fs::create_dir_all(scene.project.join("node_modules/uno")).unwrap();
    fs::write(scene.project.join("node_modules/uno/a.js"), "uno").unwrap();
    let id = scene.send(None, CLAUDE, "claude: echo nuevo > cambio");
    scene.idle(&id).await;
    let trial = scene.engine.trial(&id, CLAUDE).await.unwrap();
    let command = "cat node_modules/uno/a.js";
    let without = scene.engine.check(&id, trial.stamp.clone(), command, false, false).await.unwrap();
    assert!(!without.passed);
    let with = scene.engine.check(&id, trial.stamp.clone(), command, false, true).await.unwrap();
    assert!(with.passed, "{}", with.output);
    // Las claves no viajan, y al borrar la copia temporal las dependencias siguen en su sitio.
    let secret = scene.engine.check(&id, trial.stamp, "test -e .env", false, true).await.unwrap();
    assert!(!secret.passed);
    assert!(scene.project.join("node_modules/uno/a.js").is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn relevo_conserva_las_dos_copias_y_bloquea_choques() {
    use Agent::*;
    let scene = Scene::new().await;
    let id = scene.send(None, GPT, "gpt: echo previo > estilos");
    scene.idle(&id).await;
    scene.send(Some(&id), CLAUDE, "claude: echo parcial > menu; sin_uso\ngpt: cat menu estilos > completo");
    scene.idle(&id).await;
    scene.engine.handoff(&id, Claude, Gpt).await.unwrap();
    let job = scene.idle(&id).await;
    let copy = &job.info.lanes.gpt.workspace.as_ref().unwrap().dir;
    assert_eq!(fs::read_to_string(copy.join("completo")).unwrap().replace('\r', ""), "parcial\nprevio\n");
    assert_eq!(files(&job, Claude), ["menu"]);
    assert!(!scene.project.join("menu").exists());

    let id = scene.send(None, PAIR, "claude: echo parcial > menu; sin_uso\ngpt: echo otro > menu");
    let job = scene.idle(&id).await;
    let copy = &job.info.lanes.gpt.workspace.as_ref().unwrap().dir;
    assert!(scene.engine.handoff(&id, Claude, Gpt).await.is_err());
    assert_eq!(fs::read_to_string(copy.join("menu")).unwrap().trim(), "otro");
}

#[tokio::test(flavor = "multi_thread")]
async fn una_revision_antigua_no_encarga_otra_correccion() {
    let scene = Scene::new().await;
    let id = scene.send(None, CLAUDE, "claude: echo versión > menu\ngpt: acaba 'Falta algo'");
    scene.idle(&id).await;
    scene.engine.review(&id, Agent::Claude, Agent::Gpt).unwrap();
    let job = scene.idle(&id).await;
    let entry = job.entries.iter().find(|e| matches!(e.content, Content::Review { .. })).unwrap();
    assert!(entry.reviewed.is_some());
    assert!(scene.engine.review_diff(&id, entry.id).await.unwrap().is_empty());
    let copy = &job.info.lanes.claude.workspace.as_ref().unwrap().dir;
    fs::write(copy.join("menu"), "corregido").unwrap();
    let diff = scene.engine.review_diff(&id, entry.id).await.unwrap();
    assert_eq!(diff[0].file.path, "menu");
    assert!(scene.engine.fix(&id, entry.id).is_err());
    assert_eq!(scene.engine.working(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn perfil_por_proyecto_sin_extras_incluso_sin_git() {
    let scene = Scene::new().await;
    fs::write(scene.project.join(".env"), "secreto").unwrap();
    fs::create_dir(scene.project.join("node_modules")).unwrap();
    let mut settings = scene.engine.settings();
    settings.profiles.insert(scene.project.clone(), Default::default());
    scene.engine.save_settings(settings).unwrap();
    let saved = Settings::load(&scene.dir.join("datos/ajustes.json")).unwrap().0;
    assert!(saved.profile(&scene.project).copy.is_empty());
    assert!(!saved.profile(&scene.dir).copy.is_empty());
    let id = scene.send(None, CLAUDE, "Hola");
    let job = scene.idle(&id).await;
    let copy = &job.info.lanes.claude.workspace.as_ref().unwrap().dir;
    assert!(!copy.join(".env").exists() && !copy.join("node_modules").exists());
    assert_eq!(fs::read_to_string(scene.project.join(".env")).unwrap(), "secreto");
}

#[tokio::test(flavor = "multi_thread")]
async fn etapas_transmiten_archivos_y_la_ultima_solo_revisa() {
    let scene = Scene::new().await;
    let (id, mut plan) = scene.split(THREE, "Una tienda").await;
    plan.tasks[0].instructions = "claude: echo contrato > api".into();
    plan.tasks[1].stage = 2;
    plan.tasks[1].instructions = "gpt: cat api > cliente; echo ampliado >> api".into();
    plan.tasks.push(unified_core::job::Task {
        agent: Agent::Kimi,
        stage: 7,
        title: "Revisar".into(),
        instructions: "kimi: cat api cliente > \"$here/visto\"".into(),
    });
    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert!(job.info.pipeline.is_none(), "{:?}", job.info);
    assert_eq!(
        fs::read_to_string(scene.dir.join("visto")).unwrap().replace('\r', ""),
        "contrato\nampliado\ncontrato\n"
    );
    assert!(job.info.lanes.kimi.workspace.is_none());
    assert!(!scene.project.join("api").exists());
    let trial = scene.engine.trial(&id, PAIR).await.unwrap();
    assert!(trial.conflicts.is_empty());
    assert_eq!(trial.files.len(), 2);
    let copy = &job.info.lanes.claude.workspace.as_ref().unwrap().dir;
    fs::write(copy.join("api"), "otro contrato").unwrap();
    assert!(scene.engine.trial(&id, PAIR).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn un_fallo_para_las_etapas_pendientes_y_se_pueden_cancelar() {
    let scene = Scene::new().await;
    let (id, mut plan) = scene.split(PAIR, "Una tienda").await;
    plan.tasks[0].instructions = "claude: sin_uso".into();
    plan.tasks[1].stage = 2;
    plan.tasks[1].instructions = "gpt: echo no > cliente".into();
    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(job.info.pipeline.unwrap().current, 1);
    assert!(job.info.lanes.gpt.workspace.is_none());
    scene.engine.cancel_stages(&id).unwrap();
    assert!(scene.engine.job(&id).unwrap().info.pipeline.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn recupera_el_deshacer_si_se_interrumpe_el_guardado_de_la_entrega() {
    let scene = Scene::new().await;
    let id = scene.send(None, PAIR, "claude: echo uno > uno\ngpt: echo dos > dos");
    scene.idle(&id).await;
    let dir = scene.dir.join("datos/encargos").join(&id);
    let file = dir.join("encargo.json");
    let before = fs::read(&file).unwrap();
    let trial = scene.engine.trial(&id, PAIR).await.unwrap();
    scene.engine.deliver(&id, trial.stamp).await.unwrap();
    let entry = scene.engine.job(&id).unwrap().entries.pop().unwrap();
    drop(scene.engine);
    closed(&scene.dir).await;
    // El disco conserva el historial anterior y el registro provisional.
    fs::write(&file, before).unwrap();
    fs::write(dir.join("entrega.json"), serde_json::to_vec(&entry).unwrap()).unwrap();
    let engine = Scene::open(&scene.dir, scene.events.clone()).await;
    let job = engine.job(&id).unwrap();
    assert!(job.info.lanes.claude.changes.is_empty() && job.info.lanes.gpt.changes.is_empty());
    assert_eq!(job.entries.last().unwrap().participants, PAIR);
    engine.undo(&id, entry.id).await.unwrap();
    assert!(!scene.project.join("uno").exists() && !scene.project.join("dos").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn reintentar_una_etapa_desbloquea_la_siguiente_solo_si_acaba_bien() {
    let scene = Scene::new().await;
    let (id, mut plan) = scene.split(PAIR, "Una tienda").await;
    plan.tasks[0].instructions = "claude: [ -e \"$here/lista\" ] || sin_uso; echo listo > api".into();
    plan.tasks[1].stage = 2;
    plan.tasks[1].instructions = "gpt: cat api > cliente".into();
    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert_eq!(job.info.lanes.claude.status, Status::Failed);
    assert!(job.info.lanes.gpt.workspace.is_none());
    fs::write(scene.dir.join("lista"), "").unwrap();
    scene.engine.retry(&id, Agent::Claude, None).unwrap();
    let job = scene.idle(&id).await;
    assert!(job.info.pipeline.is_none());
    let copy = &job.info.lanes.gpt.workspace.as_ref().unwrap().dir;
    assert_eq!(fs::read_to_string(copy.join("cliente")).unwrap().trim(), "listo");
}

#[tokio::test(flavor = "multi_thread")]
async fn una_etapa_de_revision_no_sustituye_la_copia_previa_de_la_revisora() {
    let scene = Scene::new().await;
    let id = scene.send(None, GPT, "gpt: echo original > previo");
    scene.idle(&id).await;
    scene.engine.send(&scene.project, Some(&id), PAIR, true, "Un menú").unwrap();
    let mut plan = scene.wait(&id, |job| job.info.plan.is_some()).await.info.plan.unwrap();
    plan.tasks[0].instructions = "claude: echo menu > menu".into();
    plan.tasks[1].stage = 7;
    plan.tasks[1].instructions = "gpt: acaba 'Revisado'".into();
    scene.engine.start_plan(&id, plan.tasks).unwrap();
    let job = scene.idle(&id).await;
    assert!(job.info.lanes.gpt.inputs.is_empty());
    assert_eq!(files(&job, Agent::Gpt), ["previo"]);
    assert_eq!(scene.engine.trial(&id, PAIR).await.unwrap().files.len(), 2);
}
