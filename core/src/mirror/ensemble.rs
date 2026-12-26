//! Ensayos y traspasos. Los árboles provisionales solo se escriben en el espejo.
use super::*;
use crate::agent::Agent;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stamp {
    pub project: String,
    pub copies: Vec<(Agent, String, String)>,
    pub result: String,
}

#[derive(Debug, Serialize)]
pub struct Trial {
    pub stamp: Stamp,
    pub conflicts: Vec<String>,
    pub files: Vec<FileDiff>,
}

impl Mirror {
    /// La base de cada copia puede ser distinta. Darle como padre su propia base
    /// reproduce la misma fusión a tres bandas que una entrega individual.
    fn overlay(&self, tree: &str, copy: &Workspace) -> Result<(String, Vec<String>)> {
        let unresolved = self.unresolved(copy)?;
        if !unresolved.is_empty() {
            return Ok((tree.to_owned(), unresolved));
        }
        let current = self.commit(tree, &[&copy.base], "Ensayo")?;
        self.merge(&current, &copy.head)
    }

    pub(crate) fn trial(&self, copies: &[(Agent, Workspace)], inherited: &[Agent]) -> Result<Trial> {
        let project = self.project_tree()?;
        let mut result = project.clone();
        let mut conflicts = vec![];
        for (agent, copy) in copies {
            if inherited.contains(agent) {
                continue;
            }
            (result, conflicts) = self.overlay(&result, copy)?;
            if !conflicts.is_empty() {
                break;
            }
        }
        let files = if conflicts.is_empty() {
            self.protect_ignored(&project, &result)?;
            self.diff(&project, &result)?
        } else {
            vec![]
        };
        let copies = copies.iter().map(|(a, w)| (*a, w.base.clone(), w.head.clone())).collect();
        Ok(Trial { stamp: Stamp { project, copies, result }, conflicts, files })
    }

    /// Solo recibe una propuesta recién calculada por el motor, nunca rutas o
    /// identificadores de objetos enviados directamente por la ventana.
    pub(crate) fn deliver(
        &self,
        trial: &Trial,
        copies: &[&Path],
        before_write: impl FnOnce(&str, &str) -> Result<()>,
    ) -> Result<Apply> {
        let Stamp { project, result, .. } = &trial.stamp;
        ensure!(trial.conflicts.is_empty(), "Todavía hay conflictos.");
        if result == project {
            return Ok(Apply::Nothing);
        }
        let before = self.commit(project, &[], "Antes de la entrega")?;
        let after = self.commit(result, &[&before], "Entrega conjunta")?;
        ensure!(&self.project_tree()? == project, "Tu proyecto ha cambiado. Repite el ensayo.");
        self.protect_ignored(project, result)?;
        before_write(&before, &after)?;
        self.write_project(project, result, copies)?;
        Ok(Apply::Done { before, after })
    }

    /// Solo se consulta si se interrumpió la escritura de una entrega.
    pub(crate) fn delivered(&self, before: &str, after: &str) -> Result<Option<bool>> {
        let project = self.project_tree()?;
        if project == self.tree_of(after)? {
            return Ok(Some(true));
        }
        Ok((project == self.tree_of(before)?).then_some(false))
    }

    /// Importa trabajo sin modificar la copia de origen ni borrar el de destino.
    pub(crate) fn inherit(&self, target: &mut Workspace, sources: &[Workspace]) -> Result<()> {
        self.record(target)?;
        let project = self.project_tree()?;
        let (mut tree, mut conflicts) = self.overlay(&project, target)?;
        for source in sources {
            if !conflicts.is_empty() {
                break;
            }
            (tree, conflicts) = self.overlay(&tree, source)?;
        }
        ensure!(conflicts.is_empty(), "No se han juntado las copias. Chocan en {}.", conflicts.join(", "));
        let base = self.commit(&project, &[&target.base], "Proyecto antes del relevo")?;
        let head = self.commit(&tree, &[&base, &target.head], "Trabajo heredado")?;
        // Sin --force: respeta cualquier edición que haya llegado durante la fusión.
        run(git(&target.dir).args(["checkout", "--quiet", "--no-overwrite-ignore", "--detach", &head]))?;
        (target.base, target.head) = (base, head);
        Ok(())
    }

    /// Exporta una foto sin .git ni nada de lo que git ignora. Solo enlaza las carpetas de `link`:
    /// sin sus dependencias, casi ninguna prueba funciona.
    pub(crate) fn export(&self, tree: &str, dir: &Path, link: Vec<String>) -> Result<PathBuf> {
        let index = dir.join("indice");
        let root = dir.join("proyecto");
        fs::create_dir(&root)?;
        let command = || {
            let mut cmd = self.git();
            cmd.env("GIT_INDEX_FILE", &index).env("GIT_WORK_TREE", &root).current_dir(&root);
            cmd
        };
        run(command().args(["read-tree", tree]))?;
        run(command().args(["checkout-index", "--all"]))?;
        fs::remove_file(index)?;
        let photo = Workspace { dir: root.clone(), profile: None, base: String::new(), head: String::new() };
        self.bring_ignored(&photo, &CopyProfile { copy: vec![], link })?;
        let cwd = dunce::canonicalize(root.join(&self.prefix))?;
        ensure!(cwd.starts_with(dunce::canonicalize(root)?), "La carpeta sale de la copia temporal.");
        Ok(cwd)
    }
}
