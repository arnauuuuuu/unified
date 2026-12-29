//! Cambios entre dos estados del proyecto, listos para enseñarlos.

use serde::{Deserialize, Serialize};

/// Líneas que se enseñan por archivo como mucho.
const MAX_LINES: usize = 3000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: Status,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileDiff {
    #[serde(flatten)]
    pub file: FileChange,
    pub lines: Vec<Line>,
    /// Hay más líneas de las que se enseñan.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    /// `+`, `-`, ` ` o `@` (salto a otra parte del archivo).
    pub kind: char,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

/// Junta `git diff --numstat -z` (rutas y totales, sin ambigüedades) con el
/// `git diff` normal (el contenido). Los dos listan los archivos en el mismo orden.
pub fn parse(numstat: &str, patch: &str) -> Vec<FileDiff> {
    let files = parse_numstat(numstat);
    let mut patches = split_patch(patch);
    join_type_changes(&mut patches);
    let aligned = files.len() == patches.len();
    files
        .into_iter()
        .enumerate()
        .map(|(i, file)| match patches.get(i).filter(|_| aligned) {
            Some(patch) => parse_file(file, patch),
            None => FileDiff { file, lines: vec![], truncated: true },
        })
        .collect()
}

fn parse_numstat(numstat: &str) -> Vec<FileChange> {
    let mut fields = numstat.split('\0');
    let mut files = Vec::new();
    while let Some(entry) = fields.next().filter(|entry| !entry.is_empty()) {
        let mut parts = entry.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            break;
        };
        // En los renombrados la ruta va vacía y detrás vienen la antigua y la nueva.
        let (old_path, path) = if path.is_empty() {
            (fields.next().map(Into::into), fields.next().unwrap_or_default().to_owned())
        } else {
            (None, path.to_owned())
        };
        files.push(FileChange {
            status: if old_path.is_some() { Status::Renamed } else { Status::Modified },
            path,
            old_path,
            added: added.parse().unwrap_or(0),
            removed: removed.parse().unwrap_or(0),
            binary: added == "-",
        });
    }
    files
}

fn split_patch(patch: &str) -> Vec<Vec<&str>> {
    let mut files: Vec<Vec<&str>> = Vec::new();
    for line in patch.split('\n') {
        // El contenido siempre empieza por ' ', '+' o '-': esto solo puede ser una cabecera.
        if line.starts_with("diff --git ") {
            files.push(vec![line]);
        } else if let Some(file) = files.last_mut() {
            file.push(line);
        }
    }
    files
}

/// Un archivo que pasa a ser un enlace, o al revés, sale una vez en los totales y dos en el
/// contenido: borrado y vuelto a crear.
fn join_type_changes(patches: &mut Vec<Vec<&str>>) {
    let starts = |patch: &[&str], with: &str| {
        patch.iter().take_while(|line| !line.starts_with("@@")).any(|line| line.starts_with(with))
    };
    let mut i = 0;
    while i + 1 < patches.len() {
        let same = patches[i].first() == patches[i + 1].first();
        if same && starts(&patches[i], "deleted file") && starts(&patches[i + 1], "new file") {
            let created = patches.remove(i + 1);
            // Sin la cabecera que lo daría por borrado.
            patches[i].retain(|line| !line.starts_with("deleted file"));
            let content = created.into_iter().skip_while(|line| !line.starts_with("@@"));
            patches[i].extend(content);
        }
        i += 1;
    }
}

fn parse_file(mut file: FileChange, patch: &[&str]) -> FileDiff {
    let mut lines = Vec::new();
    let (mut old, mut new) = (0, 0);
    let mut in_hunk = false;
    let mut truncated = false;
    for line in patch {
        if let Some((from, to, context)) = parse_hunk(line) {
            (old, new) = (from, to);
            in_hunk = true;
            lines.push(Line { kind: '@', old: None, new: None, text: context.into() });
            continue;
        }
        if !in_hunk {
            if line.starts_with("new file") {
                file.status = Status::Added;
            } else if line.starts_with("deleted file") {
                file.status = Status::Deleted;
            }
            continue;
        }
        if lines.len() >= MAX_LINES {
            truncated = true;
            break;
        }
        let text = line.get(1..).unwrap_or_default().trim_end_matches('\r').to_owned();
        let (kind, was, is) = match line.as_bytes().first() {
            Some(b'+') => ('+', None, Some(new)),
            Some(b'-') => ('-', Some(old), None),
            Some(b' ') => (' ', Some(old), Some(new)),
            // "\ No newline at end of file" y el final del texto
            _ => continue,
        };
        old += u32::from(was.is_some());
        new += u32::from(is.is_some());
        lines.push(Line { kind, old: was, new: is, text });
    }
    FileDiff { file, lines, truncated }
}

/// `@@ -12,7 +12,9 @@ fn main() {` → (12, 12, "fn main() {")
fn parse_hunk(line: &str) -> Option<(u32, u32, &str)> {
    let (ranges, context) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let start = |range: &str| range.split(',').next()?.parse().ok();
    Some((start(old)?, start(new)?, context.trim_start()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_totales_y_contenido() {
        let numstat = [
            "2\t1\tsrc/a b.rs",
            "1\t0\tnuevo.txt",
            "-\t-\tlogo.png",
            "0\t0\t",
            "viejo.md",
            "docs/nuevo.md",
            "",
        ]
        .join("\0");
        let patch = "diff --git a/src/a b.rs b/src/a b.rs\nindex 1..2 100644\n--- a/src/a b.rs\n+++ b/src/a b.rs\n\
            @@ -3,3 +3,4 @@ fn main() {\n igual\n-- lista\n+++ suma\n+diff --git falso\n fin\n\
            diff --git a/nuevo.txt b/nuevo.txt\nnew file mode 100644\n--- /dev/null\n+++ b/nuevo.txt\n@@ -0,0 +1 @@\n+hola\n\\ No newline at end of file\n\
            diff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ\n\
            diff --git a/viejo.md b/docs/nuevo.md\nsimilarity index 100%\nrename from viejo.md\nrename to docs/nuevo.md\n";
        let files = parse(&numstat, patch);
        let summary: Vec<_> = files.iter().map(|f| (f.file.path.as_str(), f.file.status)).collect();
        assert_eq!(
            summary,
            [
                ("src/a b.rs", Status::Modified),
                ("nuevo.txt", Status::Added),
                ("logo.png", Status::Modified),
                ("docs/nuevo.md", Status::Renamed),
            ]
        );
        let lines: Vec<_> = files[0].lines.iter().map(|l| (l.kind, l.old, l.new, l.text.as_str())).collect();
        assert_eq!(
            lines,
            [
                ('@', None, None, "fn main() {"),
                (' ', Some(3), Some(3), "igual"),
                ('-', Some(4), None, "- lista"),
                ('+', None, Some(4), "++ suma"),
                ('+', None, Some(5), "diff --git falso"),
                (' ', Some(5), Some(6), "fin"),
            ]
        );
        assert_eq!(files[1].lines.last().unwrap().text, "hola");
        assert!(files[2].file.binary);
        assert_eq!(files[3].file.old_path.as_deref(), Some("viejo.md"));
    }
}
