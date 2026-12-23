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
    let shared = in_copy(&["rev-parse", "--git-common-dir"]);
    assert!(shared.ends_with("/.git"), "si no, Claude no puede ver los cambios al revisar: {shared}");

    let after =
        (scene.git(&["status", "--porcelain"]), scene.git(&["for-each-ref"]), scene.git(&["stash", "list"]));
    assert_eq!(before, after);
    assert_eq!(scene.git(&["worktree", "list"]).lines().count(), 1);
}

#[test]
fn las_copias_de_la_primera_version_siguen_sirviendo() {
    let scene = Scene::with_git();
    scene.write("a.txt", "uno\n");
    scene.commit_all();
    let (mut claude, gpt) = (scene.copy(&scene.mirror(), "claude"), scene.copy(&scene.mirror(), "gpt"));
    // Entonces, lo que ahora está en `.git` estaba un nivel más arriba.
    let mirror = fs::read_dir(scene.data.join("espejos")).unwrap().next().unwrap().unwrap().path();
    let aside = scene.data.join("aparte");
    fs::rename(mirror.join(".git"), &aside).unwrap();
    fs::remove_dir(&mirror).unwrap();
    fs::rename(&aside, &mirror).unwrap();
    for copy in [&claude, &gpt] {
        let link = fs::read_to_string(copy.dir.join(".git")).unwrap();
        fs::write(copy.dir.join(".git"), link.replace("/.git/", "/")).unwrap();
    }
    write(&claude.dir, "a.txt", "dos\n");
    // Ni que falte una copia ni haberse quedado a medias estropean las demás.
    fs::remove_dir_all(&gpt.dir).unwrap();
    fs::create_dir(mirror.join(".git")).unwrap();
    fs::rename(mirror.join("refs"), mirror.join(".git/refs")).unwrap();

    done(scene.mirror().apply(&mut claude).unwrap());
    assert_eq!(scene.read("a.txt"), "dos\n");
    assert!(mirror.join(".git/HEAD").exists() && fs::read_dir(&mirror).unwrap().count() == 1);
    scene.mirror().delete().unwrap();
    assert!(!mirror.exists());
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

/// Git para Windows viene con `core.autocrlf=true`: en el disco los archivos acaban en CRLF y
/// en el repositorio en LF. Las copias y lo que vuelve de ellas tienen que ser como en el disco.
#[test]
fn respeta_los_finales_de_linea_de_cada_archivo() {
    let scene = Scene::with_git();
    scene.git(&["config", "core.autocrlf", "true"]);
    scene.write(".gitattributes", "*.sh text eol=lf\n*.txt working-tree-encoding=UTF-16LE\n*.id ident\n");
    let files = [
        ("app.js", "uno\r\ndos\r\ntres\r\ncuatro\r\ncinco\r\n"),
        ("entrada.sh", "#!/bin/sh\necho hola\n"),
        ("mezcla.md", "a\r\nb\nc\r\n"),
        ("version.id", "$Id: a mano $\r\n"),
    ];
    files.iter().for_each(|(file, content)| scene.write(file, content));
    let utf16: Vec<u8> = "ñu\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
    fs::write(scene.project.join("notas.txt"), &utf16).unwrap();
    scene.commit_all();

    let mirror = scene.mirror();
    let mut copy = scene.copy(&mirror, "gpt");
    for (file, content) in files {
        assert_eq!(fs::read_to_string(copy.dir.join(file)).unwrap(), content, "{file} en la copia");
    }
    assert_eq!(fs::read(copy.dir.join("notas.txt")).unwrap(), utf16);

    write(&copy.dir, "app.js", "uno\r\nDOS\r\ntres\r\ncuatro\r\ncinco\r\n");
    write(&copy.dir, "nuevo.js", "nuevo\n");
    scene.write("app.js", "uno\r\ndos\r\ntres\r\ncuatro\r\nCINCO\r\n");
    mirror.record(&mut copy).unwrap();
    let changes = mirror.diff(&copy.base, &copy.head).unwrap();
    let changes: Vec<_> = changes.iter().map(|d| (d.file.path.as_str(), d.file.added)).collect();
    assert_eq!(changes, [("app.js", 1), ("nuevo.js", 1)], "solo cuenta la línea que ha cambiado");

    let (before, after) = done(mirror.apply(&mut copy).unwrap());
    assert_eq!(scene.read("app.js"), "uno\r\nDOS\r\ntres\r\ncuatro\r\nCINCO\r\n");
    assert_eq!(scene.read("nuevo.js"), "nuevo\n");
    assert_eq!(scene.git(&["status", "--porcelain"]), " M app.js\n?? nuevo.js", "nada más ha cambiado");

    done(mirror.undo(&before, &after).unwrap());
    assert_eq!(scene.read("app.js"), "uno\r\ndos\r\ntres\r\ncuatro\r\nCINCO\r\n");
    assert_eq!(scene.read("entrada.sh"), files[1].1);
}

/// Al reescribir un archivo entero, o con órdenes de la terminal, las IA no se fijan en eso.
#[test]
fn si_la_ia_cambia_los_finales_de_linea_sin_querer_se_le_devuelven() {
    let scene = Scene::with_git();
    scene.write("entero.js", "uno\r\ndos\r\ntres\r\n");
    scene.write("a medias.js", "uno\r\ndos\r\n");
    scene.write("entrada.sh", "#!/bin/sh\necho hola\n");
    scene.write("convertir.txt", "uno\r\ndos\r\n");
    fs::write(scene.project.join("imagen.bin"), b"\0\r\n\r\n").unwrap();
    scene.commit_all();
    let mirror = scene.mirror();
    let mut copy = scene.copy(&mirror, "claude");
    write(&copy.dir, "entero.js", "uno\nDOS\ntres\n");
    write(&copy.dir, "a medias.js", "uno\r\ndos\r\ntres\n");
    write(&copy.dir, "entrada.sh", "#!/bin/sh\r\necho adiós\r\n");
    write(&copy.dir, "convertir.txt", "uno\ndos\n");
    fs::write(copy.dir.join("imagen.bin"), b"\0\n\n").unwrap();
    mirror.record(&mut copy).unwrap();

    let changes = mirror.diff(&copy.base, &copy.head).unwrap();
    let changes: Vec<_> = changes.iter().map(|d| (d.file.path.as_str(), d.file.added)).collect();
    let expected = [("a medias.js", 1), ("convertir.txt", 2), ("entero.js", 1), ("entrada.sh", 1)];
    assert_eq!(changes, [&expected[..], &[("imagen.bin", 0)]].concat());

    done(mirror.apply(&mut copy).unwrap());
    assert_eq!(scene.read("entero.js"), "uno\r\nDOS\r\ntres\r\n");
    assert_eq!(scene.read("a medias.js"), "uno\r\ndos\r\ntres\r\n");
    assert_eq!(scene.read("entrada.sh"), "#!/bin/sh\necho adiós\n");
    assert_eq!(scene.read("convertir.txt"), "uno\ndos\n", "si es lo único que cambia, es a propósito");
    assert_eq!(fs::read(scene.project.join("imagen.bin")).unwrap(), b"\0\n\n");
}

/// Un archivo puede estar en git y a la vez ignorado, y dejar de estarlo en cualquier momento.
#[test]
fn sigue_al_git_del_usuario_en_lo_que_esta_ignorado() {
    let scene = Scene::with_git();
    scene.write(".gitignore", "*.log\n");
    scene.write("a.log", "a\n");
    scene.write("raro [x].log", "b\n");
    scene.write("c.txt", "c\n");
    scene.git(&["add", "--force", "a.log", "raro [[]x].log"]);
    scene.commit_all();
    let mirror = scene.mirror();
    let mut copy = scene.copy(&mirror, "claude");
    let has = |copy: &Workspace, file: &str| copy.dir.join(file).exists();
    assert!(has(&copy, "a.log") && has(&copy, "raro [x].log") && has(&copy, "c.txt"));

    scene.write("otro.log", "x\n");
    scene.write(".gitignore", "*.log\nc.txt\n");
    scene.git(&["rm", "--quiet", "--cached", "a.log", "c.txt"]);
    assert!(mirror.sync(&mut copy).unwrap().is_empty());
    assert!(!has(&copy, "a.log") && !has(&copy, "c.txt"), "ya no son del proyecto");
    assert!(has(&copy, "raro [x].log") && !has(&copy, "otro.log"));
    assert_eq!((scene.read("a.log"), scene.read("c.txt")), ("a\n".into(), "c\n".into()));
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
