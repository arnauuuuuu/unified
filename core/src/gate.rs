//! Qué se deja hacer a las IA que preguntan antes.
//!
//! Claude y GPT llevan su propia revisión y no preguntan nada. Las demás sí: unas por todo y otras
//! solo por lo que su revisión no tiene claro. Aquí nadie va a estar pendiente para contestar, así
//! que contesta Unified con dos reglas: escribir, solo dentro de la copia; y ejecutar, solo lo que
//! mira sin cambiar nada (ver [`looks`]).

use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use crate::{agent::Access, looks};

pub struct Gate {
    pub access: Access,
    /// La copia, o la parte de ella en la que trabaja.
    pub cwd: PathBuf,
}

/// Los motivos, tal como los leerán ellas.
pub const OUTSIDE: &str = "Solo puedes escribir dentro de la carpeta en la que trabajas, y no en `.git`.";
pub const LOOKING: &str = "Ahora solo puedes mirar, leyendo y buscando: no cambies nada.";
const COMMAND: &str = "Ahora solo puedes ejecutar comandos que miren sin cambiar nada, y solo dentro de \
                       la carpeta en la que trabajas.";

impl Gate {
    /// Si se le da permiso para algo. `call` es lo que quiere hacer, tal como lo ha contado.
    pub fn allows(&self, call: &Value) -> bool {
        let input = &call["rawInput"];
        let inside = |files: &[&str]| files.iter().all(|file| self.inside(&self.cwd, file).is_some());
        let files = files(call);
        match call["kind"].as_str() {
            Some("execute") => command(input).is_some_and(|command| self.looks(command, input)),
            Some("edit" | "delete" | "move") => {
                self.access == Access::Work && !files.is_empty() && inside(&files)
            }
            // Buscar en internet no toca nada. Abrir una página sí puede contarle cosas a alguien.
            Some("read" | "search" | "fetch") => {
                let searches = input["query"].is_string() || input["pattern"].is_string();
                input["url"].is_null()
                    && (searches || !files.is_empty())
                    && files.iter().all(|file| self.can_read(file))
            }
            // Los ayudantes de Grok pasan por el mismo veto que él.
            _ => call["_meta"]["x.ai/tool"]["name"] == "spawn_subagent",
        }
    }

    /// Por qué Grok no puede hacer algo, si no puede. Lo pregunta siempre, también por sus
    /// ayudantes: su revisión deja editar en cualquier sitio, y el límite lo pone esto.
    /// `edits`: si es una herramienta de las que cambian archivos.
    pub fn veto(&self, request: &Value, edits: bool) -> Option<&'static str> {
        let tool = request["toolName"].as_str().unwrap_or_default();
        let input = &request["toolInput"];
        let cwd = request["cwd"].as_str().map_or(self.cwd.clone(), PathBuf::from);
        if matches!(tool, "ask_user_question" | "enter_plan_mode") {
            return Some("No hay nadie para contestarte: decide tú lo que veas mejor y sigue.");
        }
        if self.access == Access::ReadOnly {
            return match tool {
                "read_file"
                | "list_dir"
                | "grep"
                | "todo_write"
                | "web_search"
                | "spawn_subagent"
                | "get_command_or_subagent_output"
                | "kill_command_or_subagent" => None,
                "run_terminal_command" => {
                    let fine = command(input).is_some_and(|command| {
                        self.at_root(&cwd.to_string_lossy()) && self.looks(command, input)
                    });
                    (!fine).then_some(COMMAND)
                }
                _ => Some(LOOKING),
            };
        }
        let cut = input.as_str().map(file_in_cut);
        let mut files: Vec<&str> = match &cut {
            Some(file) => file.as_deref().into_iter().collect(),
            None => named_files(input).collect(),
        };
        let edits = edits || matches!(tool, "write" | "search_replace" | "Delete");
        if edits && files.is_empty() {
            let long = "Es demasiado grande para hacerlo de una vez: hazlo por partes.";
            return Some(if cut.is_some() { long } else { OUTSIDE });
        }
        // Dónde caerá de verdad, según él. En Windows no lo dice.
        files.extend(request["resolvedPath"].as_str());
        let reads = !edits && matches!(tool, "read_file" | "list_dir" | "grep");
        let outside = files.iter().any(|file| self.inside(&cwd, file).is_none());
        (outside && !reads).then_some(OUTSIDE)
    }

    /// Lee un archivo para Kimi, que lo hace todo a través de Unified. `Err`: el error para él.
    pub fn read(&self, request: &Value) -> Result<Value, Value> {
        let path = request["path"].as_str().unwrap_or_default();
        // Lo que no le cabe en la conversación lo deja en su carpeta, para leerlo por partes.
        let own = request["sessionId"].as_str().is_some_and(|session| {
            let mut parts = Path::new(path).components();
            let above = parts.clone().any(|part| part == Component::ParentDir);
            !above && parts.any(|part| part.as_os_str() == session)
        });
        if self.access == Access::ReadOnly && !own && !self.can_read(path) {
            return Err(refusal("Solo puedes leer dentro de la carpeta en la que trabajas."));
        }
        let bytes = std::fs::read(self.cwd.join(path)).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => json!({ "code": -32002, "message": "No existe." }),
            _ => refusal(&e.to_string()),
        })?;
        // Si se leyera a medias, al guardarlo se perderían los acentos.
        let text = String::from_utf8(bytes)
            .map_err(|_| refusal("No es texto en UTF-8: míralo y cámbialo con un comando."))?;
        let number = |key: &str| request[key].as_u64().map(|number| number as usize);
        let from = number("line").unwrap_or(1).saturating_sub(1);
        let lines = text.split_inclusive('\n').skip(from).take(number("limit").unwrap_or(usize::MAX));
        Ok(json!({ "content": lines.collect::<String>() }))
    }

    /// Escribe un archivo para Kimi, si le toca.
    pub fn write(&self, request: &Value) -> Result<Value, Value> {
        if self.access == Access::ReadOnly {
            return Err(refusal(LOOKING));
        }
        let path = request["path"].as_str().unwrap_or_default();
        let file = self.inside(&self.cwd, path).ok_or_else(|| refusal(OUTSIDE))?;
        let content = request["content"].as_str().ok_or_else(|| refusal("Falta el contenido."))?;
        let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        folder.and_then(|()| std::fs::write(&file, content)).map_err(|e| refusal(&e.to_string()))?;
        Ok(json!({}))
    }

    fn looks(&self, command: &str, input: &Value) -> bool {
        // Algunas herramientas dejan elegir en qué carpeta se ejecuta.
        let elsewhere = ["cwd", "Cwd"].iter().filter_map(|key| input[key].as_str());
        elsewhere.into_iter().all(|folder| self.at_root(folder)) && looks::only(command, &self.cwd)
    }

    fn at_root(&self, folder: &str) -> bool {
        let folder = self.cwd.join(folder);
        folder == self.cwd || dunce::canonicalize(folder).ok() == dunce::canonicalize(&self.cwd).ok()
    }

    /// Para leer basta con el nombre: `node_modules` está dentro, aunque sea un enlace a la del
    /// proyecto.
    fn can_read(&self, path: &str) -> bool {
        let named = !path.starts_with('~')
            && !Path::new(path).components().any(|part| part == Component::ParentDir)
            && self.cwd.join(path).starts_with(&self.cwd)
            && !looks::escapes(&self.cwd.join(path), &self.cwd);
        named || self.inside(&self.cwd, path).is_some()
    }

    /// Dónde cae de verdad una ruta, siguiendo los enlaces, si es dentro de la copia y no en `.git`.
    fn inside(&self, from: &Path, path: &str) -> Option<PathBuf> {
        // Hay programas que quitan los espacios y las comillas de alrededor, y que entienden `~` y
        // `file://`. Y una ruta larguísima puede haber llegado cortada.
        let loose = |c: char| c.is_whitespace() || "\"'`".contains(c);
        let url = path.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("file:"));
        if path.is_empty() || path.len() > 4096 || url || path.starts_with('~') {
            return None;
        }
        if path.starts_with(loose) || path.ends_with(loose) {
            return None;
        }
        let path = from.join(path);
        // Detrás de un enlace, `..` sube desde donde lleva el enlace o desde donde está: depende del
        // programa. Tiene que caer dentro de las dos maneras.
        let mut folded = PathBuf::new();
        for part in path.components() {
            match part {
                Component::ParentDir => drop(folded.pop()),
                part => folded.push(part),
            }
        }
        self.follow(&folded).and_then(|_| self.follow(&path))
    }

    fn follow(&self, path: &Path) -> Option<PathBuf> {
        let root = dunce::canonicalize(&self.cwd).ok()?;
        let mut real = PathBuf::new();
        for part in path.components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => drop(real.pop()),
                Component::Normal(_) => {
                    real.push(part);
                    // También pone el nombre como es: ni `GIT~1` ni `.GIT` se hacen pasar por otro.
                    if real.symlink_metadata().is_ok() {
                        real = dunce::canonicalize(&real).ok()?;
                    }
                }
                part => real.push(part),
            }
        }
        let fine = |part: Component| {
            let name = part.as_os_str().to_string_lossy();
            // En Windows, `a.txt:b` escribe en un rincón escondido de `a.txt`.
            !name.eq_ignore_ascii_case(".git") && !(cfg!(windows) && name.contains(':'))
        };
        real.strip_prefix(&root).ok()?.components().all(fine).then_some(real)
    }
}

/// El comando que quiere ejecutar. Cada programa lo llama a su manera.
pub fn command(input: &Value) -> Option<&str> {
    ["command", "CommandLine"].iter().find_map(|key| input[key].as_str())
}

/// Los archivos que nombra en lo que quiere hacer.
fn named_files(input: &Value) -> impl Iterator<Item = &str> {
    let keys = [
        "file_path",
        "filePath",
        "path",
        "Path",
        "target_file",
        "target_directory",
        "target_notebook",
        "downloadPath",
    ];
    keys.into_iter().filter_map(|key| input[key].as_str())
}

/// Todos los archivos de algo que quiere hacer: los que dice y los que enseña.
pub fn files(call: &Value) -> Vec<&str> {
    let listed = [&call["locations"], &call["content"]].into_iter().filter_map(Value::as_array).flatten();
    let shown = listed.filter_map(|item| item["path"].as_str());
    named_files(&call["rawInput"]).chain(shown).map(without_url_slash).collect()
}

/// En Windows, Gemini enseña las rutas como van en una dirección: `/C:/Users/…`.
fn without_url_slash(path: &str) -> &str {
    match path.as_bytes() {
        [b'/', drive, b':', ..] if cfg!(windows) && drive.is_ascii_alphabetic() => &path[1..],
        _ => path,
    }
}

/// Si lo que manda Grok es muy largo, llega cortado: un JSON sin acabar. El nombre del archivo
/// puede haber entrado. Dentro de un texto las comillas van escapadas, así que esto es de verdad
/// la clave.
fn file_in_cut(input: &str) -> Option<String> {
    let value = &input[input.find("\"file_path\":")? + 12..];
    serde_json::Deserializer::from_str(value).into_iter::<String>().next()?.ok()
}

fn refusal(why: &str) -> Value {
    json!({ "code": -32603, "message": why })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scene {
        _temp: tempfile::TempDir,
        outside: PathBuf,
        copy: PathBuf,
    }

    impl Scene {
        fn new() -> Self {
            let temp = tempfile::tempdir().unwrap();
            let dir = dunce::canonicalize(temp.path()).unwrap();
            let (outside, copy) = (dir.join("fuera"), dir.join("tienda"));
            for folder in [&outside, &copy.join("src"), &copy.join(".git")] {
                std::fs::create_dir_all(folder).unwrap();
            }
            std::fs::write(outside.join("a.txt"), "secreto").unwrap();
            Self { _temp: temp, outside, copy }
        }

        fn gate(&self, access: Access) -> Gate {
            Gate { access, cwd: self.copy.clone() }
        }

        fn write(&self, access: Access, path: &str) -> Result<Value, Value> {
            self.gate(access).write(&json!({ "path": path, "content": "hola\n" }))
        }
    }

    #[test]
    fn escribe_solo_dentro_de_la_copia() {
        let scene = Scene::new();
        let full = scene.copy.join("src/nueva/a.js").display().to_string();
        for path in ["LEEME.md", "src/../src/b.js", &full] {
            assert_eq!(scene.write(Access::Work, path), Ok(json!({})), "{path}");
            assert!(scene.copy.join(path).is_file());
            assert!(scene.write(Access::ReadOnly, path).is_err(), "solo mirando no se escribe");
        }
        let near = format!("{}-otra/a.js", scene.copy.display());
        let away = scene.outside.join("b.txt").display().to_string();
        let quoted = format!("\"{away}\"");
        for path in [
            "",
            "../b.txt",
            "src/../../b.txt",
            "~/b.txt",
            &away,
            &quoted,
            " ../b.txt",
            &near,
            ".git/config",
            ".git",
            "src/.GIT/x",
            "file:///tmp/b.txt",
            "FILE://b.txt",
            &format!("{}../../b.txt", "src/../".repeat(700)),
        ] {
            assert!(scene.write(Access::Work, path).is_err(), "{path}");
        }
        assert!(!scene.outside.join("b.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_no_sirve_para_salir() {
        let scene = Scene::new();
        let link = |to: &str, name: &str| {
            std::os::unix::fs::symlink(to, scene.copy.join(name)).unwrap();
        };
        link("../fuera", "modulos");
        link("../fuera", "node_modules");
        link("../fuera/no-existe", "roto");
        link("src", "fuentes");
        std::fs::create_dir_all(scene.copy.join("src/una/dos")).unwrap();
        link("src/una/dos", "atajo");
        for path in [
            "modulos/b.txt",
            "modulos/../b.txt",
            "roto",
            "roto/b.txt",
            "src/../modulos/a.txt",
            // Siguiendo el enlace cae en `src`; quien no lo siga, sale.
            "atajo/../../b.txt",
        ] {
            assert!(scene.write(Access::Work, path).is_err(), "{path}");
        }
        assert!(scene.write(Access::Work, "fuentes/c.js").is_ok());
        assert!(scene.copy.join("src/c.js").is_file());
        // Leerlo sí: `node_modules` es un enlace a la del proyecto.
        let read = scene.gate(Access::ReadOnly).read(&json!({ "path": "node_modules/a.txt" }));
        assert_eq!(read, Ok(json!({ "content": "secreto" })));
        // Con otro que salga, no.
        assert!(scene.gate(Access::ReadOnly).read(&json!({ "path": "modulos/a.txt" })).is_err());
    }

    #[test]
    fn lee_para_kimi() {
        let scene = Scene::new();
        std::fs::write(scene.copy.join("a.txt"), "uno\r\ndos\r\ntres").unwrap();
        std::fs::write(scene.copy.join("viejo.txt"), b"a\xf1o").unwrap();
        let own = scene.outside.join("session_1/agents/main/tasks");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("output.log"), "largo").unwrap();
        let read = |access, path: &Path, more: Value| {
            let mut request = json!({ "path": path, "sessionId": "session_1" });
            request.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            scene.gate(access).read(&request)
        };
        let looking = Access::ReadOnly;
        let file = scene.copy.join("a.txt");
        assert_eq!(read(looking, &file, json!({})), Ok(json!({ "content": "uno\r\ndos\r\ntres" })));
        let part = read(looking, &file, json!({ "line": 2, "limit": 1 }));
        assert_eq!(part, Ok(json!({ "content": "dos\r\n" })));
        assert_eq!(read(looking, &scene.copy.join("no"), json!({})).unwrap_err()["code"], -32002);
        assert!(read(looking, &scene.copy.join("viejo.txt"), json!({})).is_err(), "no se estropea");
        assert!(read(looking, &scene.outside.join("a.txt"), json!({})).is_err());
        assert!(read(Access::Work, &scene.outside.join("a.txt"), json!({})).is_ok());
        assert!(read(looking, &own.join("output.log"), json!({})).is_ok(), "es suyo");
        assert!(read(looking, &own.join("../../../../a.txt"), json!({})).is_err());
    }

    #[test]
    fn da_permiso_a_lo_que_mira_y_a_editar_dentro() {
        let scene = Scene::new();
        let inside = scene.copy.join("a.js").display().to_string();
        let away = scene.outside.join("a.txt").display().to_string();
        let run = |command: &str| json!({ "kind": "execute", "rawInput": { "command": command } });
        let edit = |path: &str| json!({ "kind": "edit", "locations": [{ "path": path }] });
        let cases = [
            // Lo que quiere hacer, si puede trabajando y si puede mirando.
            (run("git diff main HEAD"), true, true),
            (run("npm test"), false, false),
            (json!({ "kind": "execute", "rawInput": { "CommandLine": "ls src" } }), true, true),
            (json!({ "kind": "execute", "rawInput": { "command": "ls", "cwd": "." } }), true, true),
            (json!({ "kind": "execute", "rawInput": { "command": "ls", "cwd": away } }), false, false),
            (json!({ "kind": "execute", "rawInput": { "Script": "ls" } }), false, false),
            (edit(&inside), true, false),
            (edit(&away), false, false),
            (json!({ "kind": "edit", "rawInput": {} }), false, false),
            (json!({ "kind": "edit", "locations": [{ "path": inside }, { "path": away }] }), false, false),
            (json!({ "kind": "read", "rawInput": { "Path": inside } }), true, true),
            (json!({ "kind": "read", "rawInput": { "Path": away } }), false, false),
            (json!({ "kind": "search", "rawInput": { "query": "vue 4" } }), true, true),
            (json!({ "kind": "fetch", "rawInput": { "url": "https://a.es/?clave=1" } }), false, false),
            (json!({ "kind": "other", "rawInput": { "command": "ls" } }), false, false),
            (json!({ "kind": "other", "_meta": { "x.ai/tool": { "name": "spawn_subagent" } } }), true, true),
            (json!({ "toolCallId": "de otra" }), false, false),
        ];
        for (call, working, looking) in cases {
            assert_eq!(scene.gate(Access::Work).allows(&call), working, "Trabajando: {call}");
            assert_eq!(scene.gate(Access::ReadOnly).allows(&call), looking, "Mirando: {call}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn entiende_las_rutas_de_gemini_en_windows() {
        let scene = Scene::new();
        let edit = |file: PathBuf| {
            let shown = format!("/{}", file.display().to_string().replace('\\', "/"));
            json!({ "kind": "edit", "locations": [{ "path": shown }], "rawInput": { "Path": file } })
        };
        assert!(scene.gate(Access::Work).allows(&edit(scene.copy.join("a.js"))));
        assert!(!scene.gate(Access::Work).allows(&edit(scene.outside.join("a.txt"))));
        assert!(!scene.gate(Access::Work).allows(&edit(scene.copy.join(".git/config"))));
        assert_eq!(["", "/", "/ñ:"].map(without_url_slash), ["", "/", "/ñ:"]);
    }

    #[test]
    fn a_grok_se_le_para_lo_que_se_sale() {
        let scene = Scene::new();
        let away = scene.outside.join("b.txt").display().to_string();
        let long = "a".repeat(9);
        let cases = [
            (json!({ "toolName": "write", "toolInput": { "file_path": "a.js" } }), true, false),
            (json!({ "toolName": "write", "toolInput": { "file_path": away } }), false, false),
            (json!({ "toolName": "search_replace", "toolInput": { "file_path": "../b" } }), false, false),
            // Un ayudante que trabaja en otra carpeta.
            (
                json!({ "toolName": "write", "cwd": scene.outside, "toolInput": { "file_path": "b.txt" } }),
                false,
                false,
            ),
            // Cortado: con el nombre a la vista y sin él.
            (
                json!({ "toolName": "write", "toolInput":
                    format!(r#"{{"file_path":"a.js","content":"{long} [truncated]"#) }),
                true,
                false,
            ),
            (
                json!({ "toolName": "write", "toolInput":
                    format!(r#"{{"content":"\"file_path\":\"a.js\" {long} [truncated]"#) }),
                false,
                false,
            ),
            (json!({ "toolName": "run_terminal_command", "toolInput": { "command": "ls" } }), true, true),
            // Trabajando la juzga su propia revisión.
            (
                json!({ "toolName": "run_terminal_command", "toolInput": { "command": "touch a" } }),
                true,
                false,
            ),
            (json!({ "toolName": "read_file", "toolInput": { "target_file": away } }), true, true),
            (json!({ "toolName": "read_file", "toolInput": {}, "resolvedPath": away }), true, true),
            (json!({ "toolName": "Delete", "toolInput": { "file_path": "a.js" } }), true, false),
            (json!({ "toolName": "Delete", "toolInput": { "file_path": away } }), false, false),
            // Dice una cosa y cae en otra.
            (
                json!({ "toolName": "write", "resolvedPath": away, "toolInput": { "file_path": "a.js" } }),
                false,
                false,
            ),
            // Una que no se conoce: si nombra un archivo de fuera, tampoco.
            (json!({ "toolName": "publica", "toolInput": { "path": away } }), false, false),
            (json!({ "toolName": "use_tool", "toolInput": {} }), true, false),
            (json!({ "toolName": "ask_user_question", "toolInput": {} }), false, false),
        ];
        for (request, working, looking) in cases {
            assert_eq!(scene.gate(Access::Work).veto(&request, false).is_none(), working, "{request}");
            assert_eq!(scene.gate(Access::ReadOnly).veto(&request, false).is_none(), looking, "{request}");
        }
        let unknown = json!({ "toolName": "apply_patch", "toolInput": { "patch": "*** Update File: ../b" } });
        assert!(scene.gate(Access::Work).veto(&unknown, true).is_some(), "no se sabe qué va a tocar");
    }
}
