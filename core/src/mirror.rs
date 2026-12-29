//! Copias de trabajo del proyecto, una por IA, y cómo vuelven sus cambios.
//!
//! Cada proyecto tiene un *espejo*: un repositorio git aparte, en la carpeta de datos de
//! Unified, del que salen las copias. El git del usuario, si lo hay, solo se lee: ni ramas,
//! ni commits, ni nada en su índice. Por eso también funciona en carpetas sin git, y una IA
//! no puede hacer `push` desde su copia, porque no tiene remotos.
//!
//! Los estados del proyecto se guardan como commits del espejo. Cada foto del proyecto tiene
//! como padre el estado del que partió la copia, y así git sabe hacer la fusión a tres bandas.

use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    process::{Command, Output, Stdio},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    diff::{self, FileDiff},
    disk,
    settings::{CopyProfile, Settings},
    tools,
};

mod ensemble;
mod ignored;
pub use ensemble::{Stamp, Trial};

/// `git merge-tree --write-tree` llegó en la 2.38.
const MIN_GIT: (u32, u32) = (2, 38);

/// En carpetas sin git nadie ha dicho qué ignorar: esto son dependencias y restos de compilar.
const HEAVY: &str =
    "node_modules/\n.venv/\nvenv/\n__pycache__/\n.next/\n.nuxt/\n.turbo/\n.gradle/\ntarget/\n";
const MAX_FILES_WITHOUT_GIT: usize = 20_000;

/// Lo que dejan los exploradores de archivos por donde pasan.
const LITTER: &str = ".DS_Store\nThumbs.db\ndesktop.ini\n";

/// Cada archivo, byte a byte como está en el disco. Git para Windows cambia de serie los
/// finales de línea, y en un proyecto puede haber además conversiones de texto o filtros.
const VERBATIM: &str = "* -text -ident -filter !working-tree-encoding\n";

/// Avisa y se niega si una IA usa `git stash`: es uno solo para todas las copias, y una podría
/// llevarse el trabajo de otra. Git lo llama antes de tocar nada.
const NO_STASH: &str = r#"#!/bin/sh
[ "$1" = prepared ] || exit 0
while read -r _ new ref; do
    if [ "$ref" = refs/stash ] && [ -n "$(echo "$new" | tr -d 0)" ]; then
        echo "git stash is disabled here: every agent's copy would share it. Commit to a branch instead." >&2
        exit 1
    fi
done
exit 0
"#;

pub struct Mirror {
    git_dir: PathBuf,
    /// Raíz del proyecto: la del repositorio si lo hay; si no, la carpeta elegida.
    root: PathBuf,
    /// La carpeta elegida, vista desde la raíz.
    prefix: PathBuf,
    in_git: bool,
}

/// Copia de trabajo de una IA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub dir: PathBuf,
    #[serde(default)]
    pub profile: Option<CopyProfile>,
    /// Estado del proyecto del que parte.
    pub base: String,
    /// Ese estado más el trabajo de la IA.
    pub head: String,
}

/// Qué ha pasado al llevar cambios al proyecto del usuario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Apply {
    Done {
        before: String,
        after: String,
    },
    /// Ya estaban todos.
    Nothing,
    /// Chocan con lo que hay ahora en estos archivos. No se ha tocado nada.
    Conflicts {
        files: Vec<String>,
    },
}

impl Mirror {
    /// `data` es la carpeta de datos de Unified; los espejos van dentro.
    pub fn open(project: &Path, data: &Path, settings: &Settings) -> Result<Self> {
        let mirror = Self::locate(project, data)?;
        mirror.prepare(settings)?;
        Ok(mirror)
    }

    /// Dice qué espejo le toca a una carpeta, sin escribir nada.
    pub(crate) fn locate(project: &Path, data: &Path) -> Result<Self> {
        let project = check_project(project, data)?;
        let (root, in_git) = match repository_of(&project, data)? {
            Some(root) => (root, true),
            None => (project.clone(), false),
        };
        let prefix = project.strip_prefix(&root).context("carpeta fuera del repositorio")?.to_owned();
        let name = root.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let id = fnv1a(root.as_os_str().as_encoded_bytes());
        let home = data.join("espejos").join(format!("{name}-{id:016x}"));
        // En un `.git`, como cualquier repositorio: Claude Code no se fía de las copias que
        // cuelgan de otro sitio, y al revisar no le deja ni ver los cambios.
        Ok(Self { git_dir: home.join(".git"), root, prefix, in_git })
    }

    /// Lo deja listo para usarlo. Hay que tener el turno: lo comparten todas las carpetas del repositorio.
    pub(crate) fn prepare(&self, settings: &Settings) -> Result<()> {
        let home = self.git_dir.parent().context("espejo sin carpeta")?;
        if home.join("HEAD").exists() {
            upgrade(home, &self.git_dir).context("No se han podido poner al día las copias")?;
        }
        if !self.git_dir.join("HEAD").exists() {
            self.init()?;
        }
        self.forbid_stash()?;
        self.follow_user_git(settings)
    }

    fn forbid_stash(&self) -> Result<()> {
        let hook = self.git_dir.join("hooks/reference-transaction");
        if fs::read_to_string(&hook).is_ok_and(|text| text == NO_STASH) {
            return Ok(());
        }
        fs::create_dir_all(self.git_dir.join("hooks"))?;
        fs::write(&hook, NO_STASH)?;
        #[cfg(unix)]
        fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        Ok(())
    }

    /// Raíz del proyecto, con la que se reparten los turnos y se sabe quién usa el espejo.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    fn init(&self) -> Result<()> {
        let format = if self.in_git {
            read(git(&self.root).args(["rev-parse", "--show-object-format"]))?
        } else {
            "sha1".into()
        };
        fs::create_dir_all(&self.git_dir)?;
        let mut init = git(&self.git_dir);
        init.args(["init", "--quiet", "--bare", &format!("--object-format={format}")]);
        run(init.arg(&self.git_dir))?;
        // Los estados guardados solo los conoce Unified: que git no los limpie por su cuenta.
        run(self.git().args(["config", "gc.auto", "0"]))?;
        // Las copias están más hondas que el proyecto, y ahí también usarán git las IA.
        run(self.git().args(["config", "core.longpaths", "true"]))
    }

    /// Comparte los objetos del git del usuario, para no duplicarlos, y respeta lo que ignora.
    fn follow_user_git(&self, settings: &Settings) -> Result<()> {
        let info = self.git_dir.join("info");
        fs::create_dir_all(&info)?;
        fs::write(info.join("attributes"), VERBATIM)?;
        let mut exclude = String::from(LITTER);
        if cfg!(windows) {
            // Lo crean sin querer al escribir `> nul` en Git Bash, y git no puede ni leerlo.
            exclude += "nul\n";
        }
        if self.in_git {
            let common = git_path(&self.root, &["--git-common-dir"])?;
            let objects = common.join("objects").to_string_lossy().replace('\\', "/");
            fs::write(self.git_dir.join("objects/info/alternates"), objects + "\n")?;
            if let Ok(text) = fs::read_to_string(common.join("info/exclude")) {
                exclude += &(text + "\n");
            }
            // En un clon parcial en profundidad, git tiene que saber dónde acaba la historia.
            let (from, to) = (common.join("shallow"), self.git_dir.join("shallow"));
            if from.exists() {
                fs::copy(from, to)?;
            } else if to.exists() {
                fs::remove_file(to)?;
            }
        } else {
            exclude += HEAVY;
        }
        // Un enlace a `node_modules` no lo tapa la regla habitual `node_modules/`.
        let project = self.root.join(&self.prefix);
        let profile = settings.profile(&project);
        let mut extras: BTreeSet<&str> = settings.link.iter().map(String::as_str).collect();
        if settings.profiles.contains_key(&project) {
            // Aunque falte un .gitignore, «Sin extras» excluye las rutas de serie.
            // follow_ignored conserva lo que sí esté versionado en el git del usuario.
            extras.extend(crate::settings::DEFAULT_COPY);
            extras.extend(crate::settings::DEFAULT_LINK);
            extras.extend(settings.copy.iter().chain(&profile.copy).chain(&profile.link).map(String::as_str));
        }
        // En un proyecto con varios paquetes, cada uno puede tener las suyas.
        for name in crate::settings::DEFAULT_LINK.iter().filter(|name| extras.contains(**name)) {
            exclude += &format!("{name}\n");
        }
        for name in extras.into_iter().filter(|name| is_plain(name)) {
            let path = self.prefix.join(name).to_string_lossy().replace('\\', "/");
            exclude += &format!("/{path}\n");
        }
        fs::write(info.join("exclude"), exclude)?;
        Ok(())
    }

    /// Carpeta en la que trabaja la IA: la que eligió el usuario, dentro de la copia.
    pub fn cwd(&self, workspace: &Workspace) -> PathBuf {
        workspace.dir.join(&self.prefix)
    }

    /// Nombre de la carpeta del proyecto. Las copias lo conservan porque hay herramientas
    /// que lo usan (`npm init`, `docker compose`…).
    pub fn name(&self) -> String {
        self.root.file_name().map_or("proyecto".into(), |n| n.to_string_lossy().into_owned())
    }

    /// Los archivos de la carpeta elegida, sin lo que git ignora.
    pub fn files(&self) -> Result<BTreeSet<String>> {
        let mut command = self.git_on_project();
        command.args(["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--"]);
        let inside = self.prefix.to_string_lossy().replace('\\', "/");
        let files = list(command.arg(if inside.is_empty() { "." } else { &inside }))?;
        let inside = if inside.is_empty() { inside } else { inside + "/" };
        Ok(files.iter().filter_map(|file| file.strip_prefix(&inside)).map(Into::into).collect())
    }

    /// Crea una copia con el proyecto tal como está ahora, incluido lo que no tenga commit.
    pub fn create(&self, dir: PathBuf, settings: &Settings) -> Result<Workspace> {
        if !self.in_git {
            self.check_size()?;
        }
        let commit = git(&self.root).args(["rev-parse", "--verify", "--quiet", "HEAD"]).output()?;
        let parent = (self.in_git && commit.status.success()).then(|| text(&commit));
        let parents: Vec<&str> = parent.iter().map(String::as_str).collect();
        let base = self.commit(&self.project_tree()?, &parents, "Proyecto")?;

        // Si Unified se cerró mientras la hacía, puede haber quedado a medias y a medio apuntar.
        disk::remove_dir(&dir)?;
        fs::create_dir_all(dir.parent().context("copia sin carpeta")?)?;
        let add = ["worktree", "add", "--quiet", "--force", "--force", "--detach"];
        run(self.git().args(add).arg(&dir).arg(&base))
            .context("No se ha podido crear la copia del proyecto")?;
        let profile = settings.profile(&self.root.join(&self.prefix));
        let workspace = Workspace { dir, head: base.clone(), base, profile: Some(profile.clone()) };
        self.bring_ignored(&workspace, &profile)?;
        Ok(workspace)
    }

    /// Lleva a la copia lo que haya cambiado en el proyecto desde la última vez. Devuelve los
    /// archivos en los que choca con lo que ya había hecho la IA; quedan con las marcas de
    /// conflicto de git para que los resuelva ella.
    pub fn sync(&self, workspace: &mut Workspace) -> Result<Vec<String>> {
        self.record(workspace)?;
        let tree = self.project_tree()?;
        if tree == self.tree_of(&workspace.base)? {
            return Ok(vec![]);
        }
        let project = self.commit(&tree, &[&workspace.base], "Proyecto")?;
        let (merged, conflicts) = self.merge(&project, &workspace.head)?;
        let head = self.commit(&merged, &[&project, &workspace.head], "Puesta al día")?;
        self.move_to(workspace, project, head)?;
        Ok(conflicts)
    }

    /// Guarda en el espejo lo que la IA ha dejado en su copia.
    pub fn record(&self, workspace: &mut Workspace) -> Result<()> {
        self.mend(workspace)?;
        // Si se la paró en mitad de una operación de git, el cerrojo ya no es de nadie.
        let _ = fs::remove_file(git_path(&workspace.dir, &["--git-path", "index.lock"])?);
        let known = || links(git(&workspace.dir).args(["ls-tree", "-r", "-z", &workspace.base]));
        self.open_nested(&workspace.dir, || git(&workspace.dir), known)?;
        let _ = self.keep_line_endings(workspace); // Si no se puede, su trabajo se guarda igual.
        run(git(&workspace.dir).args(["add", "--all", "--", "."]))?;
        let tree = read(git(&workspace.dir).arg("write-tree"))?;
        if tree != self.tree_of(&workspace.head)? {
            workspace.head = self.commit(&tree, &[&workspace.head], "Trabajo de la IA")?;
        }
        run(git(&workspace.dir).args(["update-ref", "--no-deref", "HEAD", &workspace.head]))
    }

    /// Si la IA ha borrado el `.git` de su copia, o ha hecho otro en su lugar, la vuelve a unir al
    /// espejo. Los archivos se quedan como estén.
    fn mend(&self, workspace: &Workspace) -> Result<()> {
        let link = workspace.dir.join(".git");
        if link.is_file() {
            return Ok(());
        }
        disk::remove_dir(&link)?;
        // Se queja si falta alguna otra copia, pero esta la arregla.
        self.git().args(["worktree", "repair"]).output()?;
        ensure!(link.is_file(), "La copia {} se ha estropeado.", workspace.dir.display());
        Ok(())
    }

    /// Al reescribir un archivo entero, las IA le cambian sin querer los finales de línea, y todas
    /// sus líneas contarían como suyas. Se le devuelven, salvo que ese sea justo el cambio.
    fn keep_line_endings(&self, workspace: &Workspace) -> Result<()> {
        let changed = ["diff-index", "-z", "--no-renames", "--diff-filter=M", &workspace.head];
        let changed = output(git(&workspace.dir).args(changed))?;
        // ":100644 100644 <antes> <ahora> M", la ruta, y así con cada uno
        let changed = String::from_utf8_lossy(&changed.stdout).into_owned();
        let mut fields = changed.split('\0');
        let mut files = vec![];
        while let (Some(info), Some(path)) = (fields.next(), fields.next()) {
            // Los enlaces, que empiezan por 12, no se tocan.
            if let [_, "100644" | "100755", before, ..] = info.split(' ').collect::<Vec<_>>()[..] {
                files.push((before, workspace.dir.join(path)));
            }
        }
        if files.is_empty() {
            return Ok(());
        }
        let ids = files.iter().map(|(id, _)| format!("{id}\n")).collect();
        let blobs = feed(git(&workspace.dir).args(["cat-file", "--batch"]), ids)?.stdout;
        let mut blobs = blobs.as_slice();
        for (_, file) in files {
            // "<id> blob <tamaño>\n", el contenido y otro salto de línea
            let end = blobs.iter().position(|byte| *byte == b'\n').context("respuesta a medias")?;
            let size = String::from_utf8_lossy(&blobs[..end]).rsplit(' ').next().unwrap_or("").parse()?;
            let (before, rest) = blobs[end + 1..].split_at_checked(size).context("respuesta a medias")?;
            blobs = rest.get(1..).unwrap_or_default();
            let Some(ending) = line_ending(before) else { continue };
            let Ok(now) = fs::read(&file) else { continue };
            let fixed = with_line_ending(&now, ending);
            if !now.contains(&0) && fixed != now && fixed != before {
                fs::write(file, fixed)?;
            }
        }
        Ok(())
    }

    /// Cambios entre dos estados guardados.
    pub fn diff(&self, from: &str, to: &str) -> Result<Vec<FileDiff>> {
        let diff = |format: &[&str]| {
            let mut git = self.git();
            // Por encima de 1 MB no se compara línea a línea: se trata como binario.
            git.args(["-c", "core.bigFileThreshold=1m", "diff", "-M", "--no-color", "--no-ext-diff"]);
            output(git.arg("--no-textconv").args(format).args([from, to]))
        };
        let (numstat, patch) = (diff(&["--numstat", "-z"])?, diff(&["--patch"])?);
        Ok(diff::parse(&String::from_utf8_lossy(&numstat.stdout), &String::from_utf8_lossy(&patch.stdout)))
    }

    /// Lleva el trabajo de la IA al proyecto del usuario, sin hacer commit. Se fusiona con lo
    /// que haya cambiado mientras tanto; si algo choca, no toca nada.
    pub fn apply(&self, workspace: &mut Workspace) -> Result<Apply> {
        self.record(workspace)?; // También lo que haya tocado el usuario a mano en la copia.
        let unresolved = self.unresolved(workspace)?;
        if !unresolved.is_empty() {
            return Ok(Apply::Conflicts { files: unresolved });
        }
        let tree = self.project_tree()?;
        let before = self.commit(&tree, &[&workspace.base], "Proyecto")?;
        let (merged, conflicts) = self.merge(&before, &workspace.head)?;
        if !conflicts.is_empty() {
            return Ok(Apply::Conflicts { files: conflicts });
        }
        let after = self.commit(&merged, &[&before, &workspace.head], "Proyecto con cambios")?;
        if merged != tree {
            self.protect_ignored(&tree, &merged)?;
            self.write_project(&tree, &merged, &[&workspace.dir])?;
        }
        if self.move_to(workspace, after.clone(), after.clone()).is_err() {
            // Sus cambios ya están en el proyecto. El resto le llegará en el siguiente turno.
            workspace.base = workspace.head.clone();
        }
        Ok(if merged == tree { Apply::Nothing } else { Apply::Done { before, after } })
    }

    /// Deshace un [`Apply::Done`], conservando lo que haya cambiado después.
    pub fn undo(&self, before: &str, after: &str) -> Result<Apply> {
        let tree = self.project_tree()?;
        let now = self.commit(&tree, &[after], "Proyecto")?;
        let target = self.commit(&self.tree_of(before)?, &[after], "Deshacer")?;
        let (merged, conflicts) = self.merge(&now, &target)?;
        if !conflicts.is_empty() {
            return Ok(Apply::Conflicts { files: conflicts });
        }
        if merged == tree {
            return Ok(Apply::Nothing);
        }
        self.protect_ignored(&tree, &merged)?;
        let after = self.commit(&merged, &[&now, &target], "Proyecto sin cambios")?;
        self.write_project(&tree, &merged, &[])?;
        Ok(Apply::Done { before: now, after })
    }

    /// Tras deshacer una entrega, devuelve a la copia el trabajo que se entregó, el que va de `base`
    /// a `head`, como pendiente. Si ya no encaja con lo que hay ahora, la deja como estaba.
    pub fn restore(&self, workspace: &mut Workspace, base: &str, head: &str) -> Result<bool> {
        self.record(workspace)?;
        let project = self.commit(&self.project_tree()?, &[base], "Proyecto")?;
        let (mut tree, mut conflicts) = self.merge(&project, head)?;
        if conflicts.is_empty() && workspace.base != workspace.head {
            // Lo que haya hecho después de aquella entrega.
            let current = self.commit(&tree, &[&workspace.base], "Trabajo recuperado")?;
            (tree, conflicts) = self.merge(&current, &workspace.head)?;
        }
        if !conflicts.is_empty() {
            return Ok(false);
        }
        let head = self.commit(&tree, &[&project, &workspace.head], "Trabajo recuperado")?;
        self.move_to(workspace, project, head)?;
        Ok(true)
    }

    /// Tira el trabajo de la IA que no esté en el proyecto: su copia vuelve a ser como él.
    pub fn discard(&self, workspace: &mut Workspace) -> Result<()> {
        self.record(workspace)?;
        let project = self.commit(&self.project_tree()?, &[&workspace.base], "Proyecto")?;
        self.move_to(workspace, project.clone(), project)
    }

    /// El proyecto está ahora en otra carpeta: se queda con el espejo del que salieron estas copias.
    pub(crate) fn adopt(&self, copies: &[Workspace], settings: &Settings) -> Result<()> {
        let home = self.git_dir.parent().context("espejo sin carpeta")?;
        // En cada copia, `.git` es un archivo: "gitdir: <espejo>/.git/worktrees/<nombre>"
        let old = copies.iter().find_map(|copy| {
            let link = fs::read_to_string(copy.dir.join(".git")).ok()?;
            let git_dir = Path::new(link.strip_prefix("gitdir: ")?.trim()).ancestors().nth(2)?;
            git_dir.join("HEAD").exists().then(|| git_dir.parent().map(Path::to_owned))?
        });
        let Some(old) = old.filter(|old| old != home) else { return self.prepare(settings) };
        ensure!(
            !home.exists(),
            "Ya hay encargos en esa carpeta. Los del proyecto que has movido no se pueden juntar con ellos."
        );
        fs::rename(&old, home)?;
        let adopted = self.prepare(settings).and_then(|()| {
            run(self.git().args(["worktree", "repair"]).args(copies.iter().map(|copy| &copy.dir)))?;
            for copy in copies {
                output(self.git().args(["ls-tree", "-r", &copy.base]))
                    .context("No parece el mismo proyecto: le falta su historia")?;
            }
            Ok(())
        });
        if adopted.is_err() {
            fs::rename(home, &old)?;
            let dirs = copies.iter().map(|copy| &copy.dir);
            let old = old.join(".git");
            git(&old).env("GIT_DIR", &old).args(["worktree", "repair"]).args(dirs).output()?;
        }
        adopted
    }

    pub fn remove(&self, workspace: &Workspace) -> Result<()> {
        // Sin pasar por git: esto borra los enlaces sin entrar en las carpetas del usuario.
        disk::remove_dir(&workspace.dir)?;
        run(self.git().args(["worktree", "prune"]))
    }

    /// Borra el espejo entero, cuando ya no queda ninguna copia.
    pub fn delete(&self) -> Result<()> {
        disk::remove_dir(self.git_dir.parent().context("espejo sin carpeta")?)
    }

    // --- Piezas de git ---------------------------------------------------------------

    /// Git sobre el espejo.
    fn git(&self) -> Command {
        let mut command = git(&self.git_dir);
        command.env("GIT_DIR", &self.git_dir);
        command
    }

    /// Git sobre la carpeta del usuario, pero anotándolo todo en el espejo.
    fn git_on_project(&self) -> Command {
        let mut command = git(&self.root);
        command
            .env("GIT_DIR", &self.git_dir)
            .env("GIT_WORK_TREE", &self.root)
            .env("GIT_INDEX_FILE", self.index());
        command
    }

    fn index(&self) -> PathBuf {
        self.git_dir.join("proyecto.index")
    }

    /// Foto del proyecto tal como está en el disco, sin tocarlo.
    fn project_tree(&self) -> Result<String> {
        let _ = fs::remove_file(self.git_dir.join("proyecto.index.lock"));
        self.open_nested_in_project()?;
        let add = |options: &[&str]| {
            let mut command = self.git_on_project();
            command.args(options).args(["add", "--all", "--ignore-errors", "--", "."]).output()
        };
        // Código 1: algún archivo no se puede leer; se sigue con el resto.
        let worked = |added: &Output| matches!(added.status.code(), Some(0 | 1));
        let mut packed = None;
        if !self.index().exists() && self.is_all_new() {
            // Como si todos fueran grandes: así van a un solo archivo en vez de a uno cada uno, que
            // en Windows tarda muchísimo. No perdona los que falla al leer; si pasa, de uno en uno.
            packed = add(&["-c", "core.bigFileThreshold=1"]).ok().filter(worked);
        }
        if packed.is_none() {
            let added = add(&[]).context("No se puede ejecutar git")?;
            ensure!(worked(&added), "git: {}", error_of(&added));
        }
        self.follow_ignored()?;
        read(self.git_on_project().arg("write-tree"))
    }

    /// Si lo que hay en el disco no está en el git del usuario: porque no tiene, o porque, como
    /// hace de serie Git para Windows, guarda los archivos con otros finales de línea.
    fn is_all_new(&self) -> bool {
        let autocrlf = ["config", "--type=bool", "--get", "core.autocrlf"];
        !self.in_git || read(git(&self.root).args(autocrlf)).is_ok_and(|value| value == "true")
    }

    /// Lo ignorado no entra en la foto, salvo lo que el usuario tenga en su git a pesar de todo.
    fn follow_ignored(&self) -> Result<()> {
        let ignored = ["ls-files", "-z", "--cached", "--ignored", "--exclude-standard"];
        let seen = list(self.git_on_project().args(ignored))?;
        let kept = if self.in_git {
            let rules = format!("--exclude-from={}", self.git_dir.join("info/exclude").display());
            list(git(&self.root).args(ignored).arg(rules))?
        } else {
            BTreeSet::new()
        };
        let update = |how: &[&str], files: Vec<&String>| {
            if files.is_empty() {
                return Ok(());
            }
            let files = files.iter().flat_map(|file| [file.as_str(), "\0"]).collect::<String>();
            let mut git = self.git_on_project();
            let done = feed(git.arg("update-index").args(how).args(["-z", "--stdin"]), files)?;
            ensure!(done.status.success(), "git: {}", error_of(&done));
            Ok(())
        };
        update(&["--force-remove"], seen.difference(&kept).collect())?;
        let is_file = |file: &&String| self.root.join(file).symlink_metadata().is_ok_and(|m| !m.is_dir());
        update(&["--add"], kept.iter().filter(is_file).collect())
    }

    fn commit(&self, tree: &str, parents: &[&str], message: &str) -> Result<String> {
        let mut command = self.git();
        command.args(["commit-tree", tree, "-m", message]);
        for parent in parents {
            command.args(["-p", parent]);
        }
        read(&mut command)
    }

    fn tree_of(&self, commit: &str) -> Result<String> {
        read(self.git().args(["rev-parse", "--verify", &format!("{commit}^{{tree}}")]))
    }

    /// Fusión a tres bandas en memoria: el árbol resultante y los archivos en conflicto.
    fn merge(&self, ours: &str, theirs: &str) -> Result<(String, Vec<String>)> {
        let merged = self
            .git()
            .args(["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", ours, theirs])
            .output()?;
        ensure!(matches!(merged.status.code(), Some(0 | 1)), "git: {}", error_of(&merged));
        let text = String::from_utf8_lossy(&merged.stdout).into_owned();
        let mut parts = text.split('\0').filter(|part| !part.is_empty()).map(str::to_owned);
        let tree = parts.next().context("git no ha devuelto la fusión")?;
        let mut conflicts: Vec<_> = parts.collect();
        conflicts.dedup();
        Ok((tree, conflicts))
    }

    /// Pone la copia en otro estado. Solo lo da por bueno si se ha escrito entero: si no, lo que
    /// falte por escribir parecería cosa de la IA, y al aplicar se desharía el trabajo del usuario.
    fn move_to(&self, workspace: &mut Workspace, base: String, head: String) -> Result<()> {
        run(git(&workspace.dir).args(["checkout", "--quiet", "--detach", "--force", &head]))?;
        (workspace.base, workspace.head) = (base, head);
        Ok(())
    }

    /// Archivos en los que la IA ha dejado marcas de conflicto sin resolver. Las que pone git al
    /// fusionar llevan detrás el identificador de un commit; cualquier otra es parte del texto.
    fn unresolved(&self, workspace: &Workspace) -> Result<Vec<String>> {
        const MARK: &str = "^(<{7,}|>{7,}) [0-9a-f]{40}";
        let changed = ["diff", "--name-only", "--no-renames", "--diff-filter=d", "-z"];
        let pattern = format!("-G{MARK}");
        let files = list(self.git().args(changed).args([&pattern, &workspace.base, &workspace.head]))?;
        let mut left = vec![];
        for files in files.into_iter().collect::<Vec<_>>().chunks(100) {
            let mut grep = self.git();
            grep.args(["--literal-pathspecs", "grep", "-l", "-z", "-E", "-e", MARK, &workspace.head, "--"]);
            // Código 1: no hay ninguna.
            let found = grep.args(files).output()?;
            ensure!(matches!(found.status.code(), Some(0 | 1)), "git: {}", error_of(&found));
            let found = text(&found);
            // "<commit>:<ruta>"
            left.extend(found.split('\0').filter_map(|line| Some(line.split_once(':')?.1.to_owned())));
        }
        Ok(left)
    }

    // --- Repositorios dentro del proyecto --------------------------------------------

    /// Git guarda como una carpeta vacía un repositorio que esté dentro de otro, y lo que hubiera
    /// en él se perdería. Aquí es una carpeta como las demás: basta con que git ya tenga apuntado
    /// algo dentro. No cuenta lo que `known` diga que es un submódulo.
    fn open_nested(
        &self,
        root: &Path,
        git: impl Fn() -> Command,
        known: impl Fn() -> Result<BTreeSet<String>>,
    ) -> Result<()> {
        let mut wrong = links(git().args(["ls-files", "--stage", "-z"]))?;
        if !wrong.is_empty() {
            let known = known()?;
            wrong.retain(|link| !known.contains(link));
        }
        let mut seen = BTreeSet::new();
        let mut empty = None;
        loop {
            let others = list(git().args(["ls-files", "-z", "--others", "--exclude-standard"]))?;
            let mut nested: BTreeSet<String> =
                others.iter().filter_map(|path| path.strip_suffix('/')).map(Into::into).collect();
            nested.append(&mut wrong);
            // Si `.git` es un archivo, es otra copia de trabajo o un submódulo.
            nested.retain(|path| !seen.contains(path) && root.join(path).join(".git").is_dir());
            if nested.is_empty() {
                return Ok(());
            }
            let empty = match &empty {
                Some(id) => id,
                None => {
                    empty.insert(text(&feed(git().args(["hash-object", "-w", "--stdin"]), String::new())?))
                }
            };
            let none = "0".repeat(empty.len());
            // No está en el disco, así que al añadir lo demás desaparece.
            let lines = nested
                .iter()
                .map(|path| format!("0 {none}\t{path}\0100644 {empty}\t{path}/.unified\0"))
                .collect::<String>();
            let done = feed(git().args(["update-index", "-z", "--index-info"]), lines)?;
            ensure!(done.status.success(), "git: {}", error_of(&done));
            seen.append(&mut nested);
        }
    }

    fn open_nested_in_project(&self) -> Result<()> {
        let known = || match self.in_git {
            true => links(git(&self.root).args(["ls-files", "--stage", "-z"])),
            false => Ok(BTreeSet::new()),
        };
        self.open_nested(&self.root, || self.git_on_project(), known)
    }

    fn check_size(&self) -> Result<()> {
        self.open_nested_in_project()?;
        let mut list = self.git_on_project();
        let files = output(list.args(["ls-files", "--others", "--exclude-standard", "-z"]))?;
        let count = files.stdout.iter().filter(|byte| **byte == 0).count();
        ensure!(
            count <= MAX_FILES_WITHOUT_GIT,
            "Esta carpeta tiene {count} archivos. Elige una más concreta, o usa git y un \
             `.gitignore` para dejar fuera lo que no sea tuyo."
        );
        Ok(())
    }
}

/// Unified 0.1 no guardaba los espejos en un `.git`: mete en él todo lo de `old`. `HEAD` se
/// quita lo último, así que si se queda a medias se termina la próxima vez.
fn upgrade(old: &Path, git_dir: &Path) -> Result<()> {
    fs::create_dir_all(git_dir)?;
    for entry in fs::read_dir(old)? {
        let entry = entry?;
        if entry.file_name() != ".git" && entry.file_name() != "HEAD" {
            fs::rename(entry.path(), git_dir.join(entry.file_name()))?;
        }
    }
    fs::copy(old.join("HEAD"), git_dir.join("HEAD"))?;
    // Les dice a las copias dónde está ahora. Se queja si falta alguna, pero arregla las demás.
    git(git_dir).env("GIT_DIR", git_dir).args(["worktree", "repair"]).output()?;
    Ok(fs::remove_file(old.join("HEAD"))?)
}

/// Comprueba que la carpeta puede ser un proyecto y devuelve su ruta definitiva.
pub fn check_project(project: &Path, data: &Path) -> Result<PathBuf> {
    let project = dunce::canonicalize(project)
        .with_context(|| format!("No encuentro la carpeta {}", project.display()))?;
    ensure!(project.is_dir(), "{} no es una carpeta.", project.display());
    let inside = |path: &Path| path.starts_with(&project);
    if dirs::home_dir().as_deref().is_some_and(inside) || inside(data) {
        bail!("Elige la carpeta de un proyecto concreto, no una que contenga toda tu carpeta personal.");
    }
    let internal = project.components().any(|part| part.as_os_str() == ".git");
    ensure!(!internal, "Esa carpeta es interna de git. Elige la del proyecto.");
    ensure!(!project.starts_with(data), "Esa carpeta es de Unified. Elige la del proyecto original.");
    Ok(project)
}

/// Comprueba que hay un git lo bastante nuevo.
pub fn check_git() -> Result<()> {
    let missing = if cfg!(target_os = "macos") {
        "Unified necesita git y no lo encuentra. Instálalo desde una terminal con: xcode-select --install"
    } else if cfg!(target_os = "linux") {
        "Unified necesita git y no lo encuentra. En Ubuntu, Debian o Mint, instálalo desde una terminal con: \
         sudo apt install git"
    } else {
        "Unified necesita git y no lo encuentra. Instálalo desde https://git-scm.com"
    };
    let version = read(git(Path::new(".")).arg("--version")).context(missing)?;
    // "git version 2.39.5 (Apple Git-154)"
    let mut numbers = version.split(' ').nth(2).unwrap_or_default().split('.').map_while(|n| n.parse().ok());
    let found: (u32, u32) = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
    ensure!(
        found >= MIN_GIT,
        "Tu git es el {}.{} y Unified necesita el {}.{} o posterior. Actualízalo desde https://git-scm.com",
        found.0,
        found.1,
        MIN_GIT.0,
        MIN_GIT.1
    );
    Ok(())
}

/// Raíz del repositorio al que pertenece la carpeta, si tiene sentido trabajar sobre él.
fn repository_of(project: &Path, data: &Path) -> Result<Option<PathBuf>> {
    let top =
        git(project).args(["rev-parse", "--show-toplevel"]).output().context("No se puede ejecutar git")?;
    ensure!(
        !error_of(&top).contains("dubious ownership"),
        "Git no abre esta carpeta porque es de otro usuario. Si te fías de ella, ejecuta en una terminal:\n\
         git config --global --add safe.directory \"{}\"",
        project.display().to_string().replace('\\', "/")
    );
    if !top.status.success() || top.stdout.is_empty() {
        return Ok(None);
    }
    let root = dunce::canonicalize(text(&top))?;
    // Hay quien tiene toda su carpeta personal en git; y una carpeta puede estar ignorada
    // por el repositorio que la contiene. En los dos casos el proyecto es la carpeta.
    let ignored = git(project).args(["check-ignore", "--quiet", "."]).status()?.success();
    Ok((check_project(&root, data).is_ok() && !ignored).then_some(root))
}

/// Rutas internas de un repositorio, que en las copias no están en `.git`.
fn git_path(dir: &Path, which: &[&str]) -> Result<PathBuf> {
    read(git(dir).args(["rev-parse", "--path-format=absolute"]).args(which)).map(PathBuf::from)
}

pub(crate) fn git(dir: &Path) -> Command {
    let mut command = Command::new(tools::git());
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    command.current_dir(dir).env("LC_ALL", "C");
    for role in ["AUTHOR", "COMMITTER"] {
        command
            .env(format!("GIT_{role}_NAME"), "Unified")
            .env(format!("GIT_{role}_EMAIL"), "unified@localhost");
    }
    for option in [
        "core.quotepath=off",
        "core.longpaths=true",
        // Nada de programas de terceros por medio.
        "core.fsmonitor=false",
        "core.hooksPath=/dev/null",
        // Git para Windows espera al disco con cada archivo que guarda: que lo haga una vez al final.
        "core.fsyncMethod=batch",
        // Con muchos archivos, escribirlos entre todos los procesadores tarda la mitad.
        "checkout.workers=0",
    ] {
        command.args(["-c", option]);
    }
    crate::hide_window(&mut command);
    command
}

fn output(command: &mut Command) -> Result<Output> {
    let output = command.output().context("No se puede ejecutar git")?;
    ensure!(output.status.success(), "git: {}", error_of(&output));
    Ok(output)
}

fn run(command: &mut Command) -> Result<()> {
    output(command).map(drop)
}

fn read(command: &mut Command) -> Result<String> {
    output(command).map(|output| text(&output))
}

/// Ejecuta un comando que devuelve archivos separados por `\0`.
pub(crate) fn list(command: &mut Command) -> Result<BTreeSet<String>> {
    let output = output(command)?;
    let files = String::from_utf8_lossy(&output.stdout);
    Ok(files.split('\0').filter(|file| !file.is_empty()).map(Into::into).collect())
}

/// Los submódulos que salen en un `ls-files --stage` o un `ls-tree`: "160000 …\t<ruta>".
fn links(command: &mut Command) -> Result<BTreeSet<String>> {
    let lines = list(command)?;
    let links = lines.iter().filter(|line| line.starts_with("160000 "));
    Ok(links.filter_map(|line| Some(line.split_once('\t')?.1.to_owned())).collect())
}

/// Ejecuta un comando dándole `input` por la entrada estándar, donde cabe cualquier lista.
fn feed(command: &mut Command, input: String) -> Result<Output> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().context("No se puede ejecutar git")?;
    let mut stdin = child.stdin.take().expect("stdin");
    // Aparte, para que no se queden los dos esperando a que el otro lea.
    std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    Ok(child.wait_with_output()?)
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).trim_end().to_owned()
}

fn error_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

/// Con qué acaban las líneas de un texto, si acaban todas igual.
fn line_ending(text: &[u8]) -> Option<&'static [u8]> {
    let mut endings = text.split_inclusive(|byte| *byte == b'\n').filter(|line| line.ends_with(b"\n"));
    let windows = endings.next()?.ends_with(b"\r\n");
    let same = endings.all(|line| line.ends_with(b"\r\n") == windows) && !text.contains(&0);
    same.then_some(if windows { b"\r\n" } else { b"\n" })
}

fn with_line_ending(text: &[u8], ending: &[u8]) -> Vec<u8> {
    let lines = text.split(|byte| *byte == b'\n').map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    lines.collect::<Vec<_>>().join(ending)
}

/// Ruta relativa y sin `..`: no sale de la carpeta.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && Path::new(name).components().all(|part| matches!(part, Component::Normal(_)))
}

/// Resumen corto y estable de una ruta, para nombrar su espejo.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}
