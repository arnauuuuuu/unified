//! Escribir en el proyecto del usuario sin perder nada suyo, tampoco lo que git ignora, y llevar a
//! las copias lo ignorado que hace falta.

use super::*;
use crate::settings::{DEFAULT_COPY, DEFAULT_LINK};

impl Mirror {
    /// Git da por prescindible lo que ignora y lo pisaría sin avisar. Pero un `.env` del
    /// usuario no está guardado en ningún otro sitio.
    pub(super) fn protect_ignored(&self, from: &str, to: &str) -> Result<()> {
        let new = ["diff", "--name-only", "--no-renames", "--diff-filter=A", "-z", from, to];
        let mut taken = BTreeSet::new();
        for file in list(self.git().args(new))? {
            let path = self.root.join(&file);
            if path.symlink_metadata().is_ok_and(|found| found.is_dir()) {
                // Donde iba el archivo hay una carpeta: se iría con todo lo que tenga.
                let inside = ["--literal-pathspecs", "ls-files", "-z", "--others", "--ignored"];
                let inside = output(
                    self.git_on_project().args(inside).arg("--exclude-standard").arg("--").arg(&file),
                )?;
                taken.append(&mut split(&inside.stdout));
            } else if path.symlink_metadata().is_ok() {
                if !self.is_same(to, &file)? {
                    taken.insert(file);
                }
            } else if let Some(above) = self.file_above(&file) {
                taken.insert(above);
            }
        }
        if taken.is_empty() {
            return Ok(());
        }
        let ignored = self.ignored(&taken)?.into_iter().collect::<Vec<_>>().join(", ");
        ensure!(
            ignored.is_empty(),
            "No se ha pasado nada: pisaría {ignored}, que ya está en tu proyecto y git lo ignora, así que \
             no se podría recuperar. Cámbialo tú a mano y pide que lo deje fuera."
        );
        Ok(())
    }

    /// Cuáles de estos archivos ignora git tal como está ahora el proyecto.
    fn ignored(&self, files: &BTreeSet<String>) -> Result<BTreeSet<String>> {
        let files = files.iter().flat_map(|file| [file.as_str(), "\0"]).collect();
        let ignored = feed(self.git_on_project().args(["check-ignore", "--stdin", "-z"]), files)?;
        ensure!(matches!(ignored.status.code(), Some(0 | 1)), "git: {}", error_of(&ignored));
        Ok(split(&ignored.stdout))
    }

    /// Si en el disco ya está justo lo que se iba a escribir.
    fn is_same(&self, tree: &str, file: &str) -> Result<bool> {
        let path = self.root.join(file);
        if !path.symlink_metadata()?.is_file() {
            return Ok(false);
        }
        let there = read(self.git().args(["hash-object", "--no-filters", "--"]).arg(path))?;
        Ok(read(self.git().args(["rev-parse", &format!("{tree}:{file}")]))? == there)
    }

    /// El archivo o enlace que ocupa el sitio de alguna de las carpetas que llevan a `file`.
    fn file_above(&self, file: &str) -> Option<String> {
        let mut above = Path::new(file).ancestors().skip(1).filter(|path| !path.as_os_str().is_empty());
        let found =
            above.find(|path| self.root.join(path).symlink_metadata().is_ok_and(|found| !found.is_dir()))?;
        Some(found.to_string_lossy().replace('\\', "/"))
    }

    /// Escribe en el proyecto lo que cambia entre dos estados, o nada: si algo falla, lo deja como
    /// estaba. `copies`: de qué copias viene.
    pub(super) fn write_project(&self, from: &str, to: &str, copies: &[&Path]) -> Result<()> {
        let written = run(self.git_on_project().args(["read-tree", "-m", "-u", from, to]))
            .and_then(|()| self.keep_untracked(from, to, copies));
        let Err(problem) = written else { return Ok(()) };
        match self.roll_back(from, to) {
            Ok(()) => Err(problem)
                .context("No se han podido escribir los cambios. Tu proyecto se ha quedado como estaba"),
            Err(e) => Err(problem.context(format!(
                "Los cambios se han escrito a medias y no se ha podido dejar el proyecto como estaba ({e:#}). \
                 Revisa {}",
                self.changed_files(from, to).unwrap_or_default().into_iter().collect::<Vec<_>>().join(", ")
            ))),
        }
    }

    fn changed_files(&self, from: &str, to: &str) -> Result<BTreeSet<String>> {
        list(self.git().args(["diff", "--name-only", "--no-renames", "-z", from, to]))
    }

    /// Sacar un `.env` de git no es borrarlo. Si la IA lo deja en su copia y git pasa a ignorarlo,
    /// el del usuario se queda donde está.
    fn keep_untracked(&self, from: &str, to: &str, copies: &[&Path]) -> Result<()> {
        let gone = ["diff", "--name-only", "--no-renames", "--diff-filter=D", "-z", from, to];
        let mut gone = list(self.git().args(gone))?;
        gone.retain(|file| {
            copies.iter().any(|copy| copy.join(file).is_file()) && self.file_above(file).is_none()
        });
        if gone.is_empty() {
            return Ok(());
        }
        let kept = self.ignored(&gone)?;
        if kept.is_empty() {
            return Ok(());
        }
        let index = self.git_dir.join("rescate.index");
        let _ = fs::remove_file(&index);
        let mut command = self.git_on_project();
        command.env("GIT_INDEX_FILE", &index).args(["--literal-pathspecs", "checkout", "--quiet", from]);
        let kept = kept.iter().flat_map(|file| [file.as_str(), "\0"]).collect();
        let done = feed(command.args(["--pathspec-from-file=-", "--pathspec-file-nul"]), kept)?;
        let _ = fs::remove_file(&index);
        ensure!(done.status.success(), "git: {}", error_of(&done));
        Ok(())
    }

    /// Devuelve a como estaban en `from` los archivos que iban a cambiar, y solo esos.
    fn roll_back(&self, from: &str, to: &str) -> Result<()> {
        let now = self.project_tree()?;
        let index = self.git_dir.join("rescate.index");
        let _ = fs::remove_file(&index);
        let git = || {
            let mut command = self.git();
            command.env("GIT_INDEX_FILE", &index);
            command
        };
        run(git().args(["read-tree", &now]))?;
        // ":<modo> <modo> <id> <id> <estado>", la ruta, y así con cada uno
        let changed = output(self.git().args(["diff-tree", "-r", "-z", "--raw", "--no-renames", to, from]))?;
        let changed = String::from_utf8_lossy(&changed.stdout).into_owned();
        let mut fields = changed.split('\0');
        let (mut gone, mut back) = (String::new(), String::new());
        while let (Some(info), Some(path)) = (fields.next(), fields.next()) {
            if let [_, mode, _, id, ..] = info.split(' ').collect::<Vec<_>>()[..] {
                let (list, mode) = if mode == "000000" { (&mut gone, "0") } else { (&mut back, mode) };
                *list += &format!("{mode} {id}\t{path}\0");
            }
        }
        for lines in [gone, back] {
            let done = feed(git().args(["update-index", "--replace", "-z", "--index-info"]), lines)?;
            ensure!(done.status.success(), "git: {}", error_of(&done));
        }
        let before = read(git().arg("write-tree"))?;
        let _ = fs::remove_file(&index);
        run(self.git_on_project().args(["read-tree", "-m", "-u", &now, &before]))
    }

    /// Copia o enlaza lo que git ignora pero hace falta para trabajar: `.env`, `node_modules`…
    pub(super) fn bring_ignored(&self, workspace: &Workspace, profile: &CopyProfile) -> Result<()> {
        let (project, copy) = (self.root.join(&self.prefix), self.cwd(workspace));
        let (nested_files, nested_dirs) = self.nested_extras(profile)?;
        for name in profile.copy.iter().filter(|name| is_plain(name)).chain(&nested_files) {
            let (from, to) = (project.join(name), copy.join(name));
            if from.is_file() && !to.exists() {
                // Si la carpeta es un enlace a otro sitio que desde la copia no existe, se queda sin él.
                if fs::create_dir_all(to.parent().context("archivo sin carpeta")?).is_ok() {
                    fs::copy(from, to)?;
                }
            }
        }
        for name in profile.link.iter().filter(|name| is_plain(name)).chain(&nested_dirs) {
            let (from, to) = (project.join(name), copy.join(name));
            if from.is_dir() && !to.exists() {
                if fs::create_dir_all(to.parent().context("carpeta sin carpeta")?).is_err() {
                    continue;
                }
                if name.ends_with("node_modules") && self.has_own_packages(&from) {
                    self.link_packages(&from, &to, &workspace.dir)?;
                } else {
                    link(&from, &to)?;
                }
            }
        }
        Ok(())
    }

    /// Lo mismo, en las carpetas de dentro: cada paquete de un proyecto puede tener su `.env` y su
    /// `node_modules`. Solo con los nombres de siempre; los que escribe el usuario son rutas.
    fn nested_extras(&self, profile: &CopyProfile) -> Result<(Vec<String>, Vec<String>)> {
        let common = |names: &[String], usual: &[&str]| -> Vec<String> {
            names
                .iter()
                .filter(|name| !name.contains('/') && usual.contains(&name.as_str()))
                .cloned()
                .collect()
        };
        let (files, dirs) = (common(&profile.copy, &DEFAULT_COPY), common(&profile.link, &DEFAULT_LINK));
        if files.is_empty() && dirs.is_empty() {
            return Ok((vec![], vec![]));
        }
        let mut command = self.git_on_project();
        command.args([
            "--literal-pathspecs",
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
        ]);
        let inside = self.prefix.to_string_lossy().replace('\\', "/");
        // Con --directory no entra en lo que esté ignorado entero, que puede ser enorme.
        let found = list(command.args(["--directory", "--", if inside.is_empty() { "." } else { &inside }]))?;
        let inside = if inside.is_empty() { inside } else { inside + "/" };
        let pick = |names: &[String]| -> Vec<String> {
            let found = found.iter().filter_map(|path| path.trim_end_matches('/').strip_prefix(&inside));
            let nested =
                found.filter(|path| path.rsplit_once('/').is_some_and(|(_, n)| names.iter().any(|x| x == n)));
            nested.map(Into::into).collect()
        };
        Ok((pick(&files), pick(&dirs)))
    }

    /// A qué carpeta del propio proyecto lleva un enlace de `node_modules`, vista desde la raíz.
    fn own_package(&self, entry: &Path) -> Option<PathBuf> {
        let target = dunce::canonicalize(entry).ok()?;
        let inside = target.strip_prefix(&self.root).ok()?;
        let linked =
            fs::read_link(entry).is_ok() && !inside.components().any(|c| c.as_os_str() == "node_modules");
        linked.then(|| inside.to_owned())
    }

    fn has_own_packages(&self, dir: &Path) -> bool {
        entries(dir).any(|entry| {
            self.own_package(&entry).is_some()
                || (is_group(&entry) && entries(&entry).any(|entry| self.own_package(&entry).is_some()))
        })
    }

    /// Los paquetes del propio proyecto tienen que ser los de la copia: si no, la IA probaría el
    /// código de antes y podría escribir en el original. Los demás se enlazan uno a uno.
    fn link_packages(&self, from: &Path, to: &Path, copy: &Path) -> Result<()> {
        fs::create_dir_all(to)?;
        for entry in entries(from) {
            let place = to.join(entry.file_name().unwrap_or_default());
            if let Some(own) = self.own_package(&entry) {
                link(&copy.join(own), &place)?;
            } else if is_group(&entry) {
                self.link_packages(&entry, &place, copy)?;
            } else {
                link(&entry, &place)?;
            }
        }
        Ok(())
    }
}

fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path())
}

/// `@empresa/…` y `.bin/…`, que tienen dentro los paquetes o sus programas.
fn is_group(entry: &Path) -> bool {
    let name = entry.file_name().unwrap_or_default().to_string_lossy();
    (name.starts_with('@') || name == ".bin") && entry.symlink_metadata().is_ok_and(|found| found.is_dir())
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) -> Result<()> {
    Ok(std::os::unix::fs::symlink(from, to)?)
}

/// Una unión no necesita permisos especiales, pero no llega a carpetas de red ni vale para archivos.
#[cfg(windows)]
fn link(from: &Path, to: &Path) -> Result<()> {
    if from.is_file() {
        fs::copy(from, to)?;
    } else {
        let _ = junction::create(from, to);
    }
    Ok(())
}

fn split(output: &[u8]) -> BTreeSet<String> {
    let text = String::from_utf8_lossy(output);
    text.split('\0').filter(|file| !file.is_empty()).map(Into::into).collect()
}
