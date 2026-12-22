//! Las copias de trabajo, con git de verdad: qué ve cada IA y cómo vuelven sus cambios.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use unified_core::{
    diff::Status,
    mirror::{Apply, Mirror, Workspace, check_project},
    settings::Settings,
};

struct Scene {
    _temp: tempfile::TempDir,
    project: PathBuf,
    data: PathBuf,
}

impl Scene {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let (project, data) = (base.join("mi tienda"), base.join("datos"));
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&data).unwrap();
        Self { _temp: temp, project, data }
    }

    fn with_git() -> Self {
        let scene = Self::new();
        scene.git(&["init", "--quiet", "-b", "main"]);
        scene
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(&self.project)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).trim_end().to_owned()
    }

    fn commit_all(&self) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "-m", "inicial"]);
    }

    fn write(&self, file: &str, content: &str) {
        write(&self.project, file, content);
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.project.join(file)).unwrap()
    }

    fn mirror(&self) -> Mirror {
        Mirror::open(&self.project, &self.data, &Settings::default()).unwrap()
    }

    fn copy(&self, mirror: &Mirror, who: &str) -> Workspace {
        mirror.create(self.data.join("copias").join(who).join("mi tienda"), &Settings::default()).unwrap()
    }
}

fn write(root: &Path, file: &str, content: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn done(apply: Apply) -> (String, String) {
    match apply {
        Apply::Done { before, after } => (before, after),
        other => panic!("esperaba que se aplicara: {other:?}"),
    }
}

#[test]
fn la_copia_es_el_proyecto_tal_como_esta_y_el_git_del_usuario_no_se_toca() {
    let scene = Scene::with_git();
    scene.write(".gitignore", "node_modules/\n.env\n*.log\n");
    scene.write("src/a.txt", "uno\n");
    scene.write("importante.log", "ignorado pero en git\n");
    scene.git(&["add", "--force", "importante.log"]);
    scene.commit_all();
    scene.write("src/a.txt", "uno\nsin guardar\n");
    scene.write("nuevo.txt", "sin seguimiento\n");
    scene.write(".env", "CLAVE=1\n");
    scene.write("node_modules/lib/index.js", "x\n");
    scene.write("basura.log", "x\n");
    let before =
        (scene.git(&["status", "--porcelain"]), scene.git(&["for-each-ref"]), scene.git(&["stash", "list"]));

    let mirror = scene.mirror();
    let copy = scene.copy(&mirror, "claude");

    let read = |file: &str| fs::read_to_string(copy.dir.join(file)).unwrap();
    assert_eq!(read("src/a.txt"), "uno\nsin guardar\n");
    assert_eq!(read("nuevo.txt"), "sin seguimiento\n");
    assert_eq!(read("importante.log"), "ignorado pero en git\n");
    assert_eq!(read(".env"), "CLAVE=1\n", "lo ignorado que hace falta también llega");
    assert_eq!(read("node_modules/lib/index.js"), "x\n");
    assert!(!copy.dir.join("basura.log").exists());

    let in_copy = |args: &[&str]| {
        let output = Command::new("git").current_dir(&copy.dir).args(args).output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim_end().to_owned()
    };
    assert_eq!(in_copy(&["status", "--porcelain"]), "", "la copia empieza limpia");
    assert!(in_copy(&["log", "--format=%s"]).ends_with("inicial"), "conserva la historia");
    assert_eq!(in_copy(&["remote"]), "", "no hay a dónde hacer push");

    let after =
        (scene.git(&["status", "--porcelain"]), scene.git(&["for-each-ref"]), scene.git(&["stash", "list"]));
    assert_eq!(before, after);
    assert_eq!(scene.git(&["worktree", "list"]).lines().count(), 1);
}

#[test]
fn los_cambios_de_las_dos_y_los_del_usuario_se_juntan() {
    let scene = Scene::with_git();
    scene.write("a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
    scene.write("viejo.txt", "adiós\n");
    scene.commit_all();
    let mirror = scene.mirror();
    let (mut claude, mut gpt) = (scene.copy(&mirror, "claude"), scene.copy(&mirror, "gpt"));

    write(&claude.dir, "a.txt", "UNO\n2\n3\n4\n5\n6\n7\n8\n9\n");
    write(&claude.dir, "web/nueva.html", "<p>\n");
    fs::remove_file(claude.dir.join("viejo.txt")).unwrap();
    write(&gpt.dir, "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\nNUEVE\n");
    scene.write("a.txt", "1\n2\n3\n4\nCINCO\n6\n7\n8\n9\n");
    mirror.record(&mut claude).unwrap();
    mirror.record(&mut gpt).unwrap();

    let changes: Vec<_> = mirror
        .diff(&claude.base, &claude.head)
        .unwrap()
        .into_iter()
        .map(|d| (d.file.path, d.file.status, d.file.added, d.file.removed))
        .collect();
    assert_eq!(
        changes,
        [
            ("a.txt".into(), Status::Modified, 1, 1),
            ("viejo.txt".into(), Status::Deleted, 0, 1),
            ("web/nueva.html".into(), Status::Added, 1, 0),
        ]
    );

    done(mirror.apply(&mut claude).unwrap());
    done(mirror.apply(&mut gpt).unwrap());
    assert_eq!(scene.read("a.txt"), "UNO\n2\n3\n4\nCINCO\n6\n7\n8\nNUEVE\n");
    assert_eq!(scene.read("web/nueva.html"), "<p>\n");
    assert!(!scene.project.join("viejo.txt").exists());
    assert_eq!(scene.git(&["log", "--format=%s"]), "inicial", "sin commits nuevos");
    assert_eq!(mirror.apply(&mut gpt).unwrap(), Apply::Nothing);

    // En la siguiente ronda Claude ya ve lo que hicieron GPT y el usuario.
    assert!(mirror.sync(&mut claude).unwrap().is_empty());
    assert_eq!(fs::read_to_string(claude.dir.join("a.txt")).unwrap(), scene.read("a.txt"));
    assert!(mirror.diff(&claude.base, &claude.head).unwrap().is_empty());
}

#[test]
fn si_choca_no_toca_nada_y_la_ia_puede_resolverlo() {
    let scene = Scene::with_git();
    scene.write("precio.txt", "iva = 0\n");
    scene.write("otro.txt", "x\n");
    scene.commit_all();
    let mirror = scene.mirror();
    let (mut claude, mut gpt) = (scene.copy(&mirror, "claude"), scene.copy(&mirror, "gpt"));
    write(&claude.dir, "precio.txt", "iva = 21\n");
    write(&gpt.dir, "precio.txt", "iva = calcular()\n");
    write(&gpt.dir, "otro.txt", "y\n");
    mirror.record(&mut claude).unwrap();
    mirror.record(&mut gpt).unwrap();
    done(mirror.apply(&mut claude).unwrap());

    let conflict = Apply::Conflicts { files: vec!["precio.txt".into()] };
    assert_eq!(mirror.apply(&mut gpt).unwrap(), conflict);
    assert_eq!(scene.read("precio.txt"), "iva = 21\n");
    assert_eq!(scene.read("otro.txt"), "x\n", "ni siquiera lo que no chocaba");

    assert_eq!(mirror.sync(&mut gpt).unwrap(), ["precio.txt"]);
    let marked = fs::read_to_string(gpt.dir.join("precio.txt")).unwrap();
    assert!(marked.contains("<<<<<<<") && marked.contains("iva = 21") && marked.contains("calcular()"));
    assert_eq!(mirror.apply(&mut gpt).unwrap(), conflict, "con las marcas puestas no se aplica");

    write(&gpt.dir, "precio.txt", "iva = calcular(21)\n");
    mirror.record(&mut gpt).unwrap();
    done(mirror.apply(&mut gpt).unwrap());
    assert_eq!(scene.read("precio.txt"), "iva = calcular(21)\n");
    assert_eq!(scene.read("otro.txt"), "y\n");
}

#[test]
fn deshacer_conserva_lo_que_vino_despues() {
    let scene = Scene::with_git();
    scene.write("a.txt", "1\n2\n3\n4\n5\n");
    scene.commit_all();
    let mirror = scene.mirror();
    let mut claude = scene.copy(&mirror, "claude");
    write(&claude.dir, "a.txt", "UNO\n2\n3\n4\n5\n");
    write(&claude.dir, "nuevo.txt", "x\n");
    mirror.record(&mut claude).unwrap();
    let (before, after) = done(mirror.apply(&mut claude).unwrap());
    scene.write("a.txt", "UNO\n2\n3\n4\nCINCO\n");

    done(mirror.undo(&before, &after).unwrap());
    assert_eq!(scene.read("a.txt"), "1\n2\n3\n4\nCINCO\n");
    assert!(!scene.project.join("nuevo.txt").exists());
}

#[test]
fn funciona_en_carpetas_sin_git() {
    let scene = Scene::new();
    scene.write("index.html", "<h1>hola</h1>\n");
    scene.write("node_modules/lib/index.js", "x\n");
    let mirror = scene.mirror();
    let mut gpt = scene.copy(&mirror, "gpt");
    assert!(gpt.dir.join("node_modules").is_symlink(), "lo pesado se enlaza, no se copia");
    write(&gpt.dir, "index.html", "<h1>adiós</h1>\n");
    mirror.record(&mut gpt).unwrap();
    let files = mirror.diff(&gpt.base, &gpt.head).unwrap();
    assert_eq!(files.len(), 1, "el enlace no cuenta como cambio");

    done(mirror.apply(&mut gpt).unwrap());
    assert_eq!(scene.read("index.html"), "<h1>adiós</h1>\n");
    assert!(!scene.project.join(".git").exists());

    // Borrar la copia no puede llevarse por delante la carpeta enlazada.
    mirror.remove(&gpt).unwrap();
    assert!(!gpt.dir.exists());
    assert_eq!(scene.read("node_modules/lib/index.js"), "x\n");
}

#[test]
fn se_puede_elegir_una_subcarpeta_del_repositorio() {
    let scene = Scene::with_git();
    scene.write("web/index.html", "a\n");
    scene.write("api/main.rs", "b\n");
    scene.commit_all();
    let mirror = Mirror::open(&scene.project.join("web"), &scene.data, &Settings::default()).unwrap();
    let mut copy = scene.copy(&mirror, "claude");
    assert_eq!(mirror.cwd(&copy), copy.dir.join("web"));
    write(&copy.dir, "api/main.rs", "c\n");
    mirror.record(&mut copy).unwrap();
    done(mirror.apply(&mut copy).unwrap());
    assert_eq!(scene.read("api/main.rs"), "c\n");
}

#[test]
fn funciona_en_un_repositorio_recien_creado() {
    let scene = Scene::with_git();
    scene.write("a.txt", "a\n");
    let mirror = scene.mirror();
    let mut copy = scene.copy(&mirror, "claude");
    write(&copy.dir, "b.txt", "b\n");
    mirror.record(&mut copy).unwrap();
    done(mirror.apply(&mut copy).unwrap());
    assert_eq!(scene.git(&["status", "--porcelain"]), "?? a.txt\n?? b.txt");
}

#[test]
fn aunque_la_ia_haga_commits_o_ramas_no_se_pierde_nada() {
    let scene = Scene::with_git();
    scene.write("a.txt", "a\n");
    scene.commit_all();
    let mirror = scene.mirror();
    let mut copy = scene.copy(&mirror, "claude");
    write(&copy.dir, "a.txt", "b\n");
    for args in [&["checkout", "-q", "-b", "mia"][..], &["commit", "-qam", "yo misma"]] {
        let git = Command::new("git")
            .current_dir(&copy.dir)
            .args(["-c", "user.name=c", "-c", "user.email=c@c"])
            .args(args)
            .status();
        assert!(git.unwrap().success());
    }
    write(&copy.dir, "c.txt", "c\n");
    mirror.record(&mut copy).unwrap();
    done(mirror.apply(&mut copy).unwrap());
    assert_eq!((scene.read("a.txt"), scene.read("c.txt")), ("b\n".into(), "c\n".into()));
    assert_eq!(scene.git(&["branch", "--format=%(refname:short)"]), "main");
}

/// Lo que git ignora no está en ningún sitio más: si se pisa, no hay forma de recuperarlo.
#[test]
fn no_pisa_lo_que_git_ignora_en_el_proyecto() {
    let scene = Scene::with_git();
    scene.write(".gitignore", ".env\n");
    scene.commit_all();
    scene.write(".env", "CLAVE=la buena\n");
    let mirror = scene.mirror();
    let mut copy = scene.copy(&mirror, "claude");
    write(&copy.dir, ".gitignore", "\n");
    write(&copy.dir, ".env", "CLAVE=otra\n");
    write(&copy.dir, "nuevo.txt", "x\n");
    mirror.record(&mut copy).unwrap();

    let error = mirror.apply(&mut copy).unwrap_err().to_string();
    assert!(error.contains(".env") && !error.contains("nuevo.txt"), "{error}");
    assert_eq!(scene.read(".env"), "CLAVE=la buena\n");
    assert!(!scene.project.join("nuevo.txt").exists());
}

#[test]
fn no_acepta_carpetas_que_no_son_un_proyecto() {
    let scene = Scene::with_git();
    assert!(check_project(&scene.project.join(".git"), &scene.data).is_err());
    assert!(check_project(&scene.project.join(".git/hooks"), &scene.data).is_err());
    assert!(check_project(&dirs::home_dir().unwrap(), &scene.data).is_err());
    assert!(check_project(&scene.data, &scene.data).is_err());
    assert!(check_project(&scene.project.join("no-existe"), &scene.data).is_err());
    assert!(check_project(&scene.project, &scene.data).is_ok());
}
