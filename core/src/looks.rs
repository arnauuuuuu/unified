//! Qué comandos solo miran.
//!
//! Hay programas que piden permiso hasta para leer, y otros que dan por inofensivo lo que no
//! lo es. Unified deja pasar lo que sin duda solo mira, y nada más. No hace falta acertar
//! siempre: si se rechaza algo inofensivo, la IA busca otra forma de verlo.

use std::path::Path;

use crate::settings::DEFAULT_LINK;

/// Las consolas en las que puede acabar un comando. No entienden igual las barras ni las comillas.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Console {
    Unix,
    GitBash,
    PowerShell,
}

/// Si `command` solo mira, y solo dentro de la copia.
pub fn only(command: &str, cwd: &Path) -> bool {
    // En Windows no se sabe cuál de las dos usará: tiene que valer en ambas.
    let consoles: &[Console] =
        if cfg!(windows) { &[Console::GitBash, Console::PowerShell] } else { &[Console::Unix] };
    consoles
        .iter()
        .all(|console| check(command, &cwd.to_string_lossy(), *console) && follows(command, cwd, *console))
}

/// Si ninguna de las rutas que nombra pasa por un enlace que lleve fuera de la copia.
fn follows(command: &str, cwd: &Path, console: Console) -> bool {
    let mut here = cwd.to_owned();
    parse(command, console).into_iter().flatten().all(|words| {
        let inside = words[1..].iter().all(|word| !escapes(&here.join(&word.text), cwd));
        if name(&words[0], console) == "cd" {
            here = here.join(words.get(1).map_or("", |dir| &dir.text));
        }
        inside
    })
}

/// Si para llegar a `path`, que está dentro de `cwd`, hay que pasar por un enlace que sale de él.
/// Lo que comparte con el proyecto es la excepción: ese enlace lo ha puesto Unified.
pub fn escapes(path: &Path, cwd: &Path) -> bool {
    let (Ok(rest), Ok(real)) = (path.strip_prefix(cwd), dunce::canonicalize(cwd)) else { return false };
    let mut here = cwd.to_owned();
    for part in rest.components() {
        here.push(part);
        if !here.symlink_metadata().is_ok_and(|found| found.is_symlink()) {
            continue;
        }
        if DEFAULT_LINK.iter().any(|name| part.as_os_str() == *name) || shared(&here, cwd) {
            return false;
        }
        if dunce::canonicalize(&here).is_ok_and(|target| !target.starts_with(&real)) {
            return true;
        }
    }
    false
}

/// Los que pone Unified llevan a lo mismo del proyecto: la misma ruta, dentro de un repositorio.
fn shared(link: &Path, cwd: &Path) -> bool {
    let (Ok(target), Ok(rest)) = (link.read_link(), link.strip_prefix(cwd)) else { return false };
    let project = target.ancestors().nth(rest.components().count());
    target.is_absolute() && target.ends_with(rest) && project.is_some_and(|dir| dir.join(".git").exists())
}

fn check(command: &str, cwd: &str, console: Console) -> bool {
    let Some(parts) = parse(command, console).filter(|parts| !parts.is_empty()) else { return false };
    let mut moved = false;
    parts.iter().all(|words| {
        let program = name(&words[0], console);
        let args = &words[1..];
        if program == "cd" {
            // Con `cd a || cd b` se puede quedar en cualquiera de las dos: basta con haber salido una vez.
            moved |= !args.first().is_some_and(|dir| {
                same(&dir.text, console) == same(cwd, console) || mangled(&dir.text, console)
            });
        }
        // Una carpeta del proyecto puede hacerse pasar por un repositorio, con órdenes propias.
        !(moved && program == "git") && harmless(&program, args, cwd, console)
    })
}

#[derive(Default)]
struct Word {
    text: String,
    quoted: bool,
    /// Tiene comodines: la consola lo cambia por nombres de archivos.
    wild: bool,
    /// Y esos nombres podrían pasar por opciones.
    loose: bool,
}

fn is_option(word: &Word) -> bool {
    !word.quoted && word.text.starts_with('-') && !word.text.starts_with("--")
}

/// Separa una línea en sus comandos (`a && b | c`), y cada uno en palabras. `None` si tiene algo
/// más que comandos seguidos: redirecciones, variables, unos comandos dentro de otros…
fn parse(line: &str, console: Console) -> Option<Vec<Vec<Word>>> {
    let line: Vec<char> = line.trim().chars().collect();
    let odd = |c: char| (c.is_control() || c.is_whitespace()) && !matches!(c, ' ' | '\t');
    // Para PowerShell estas comillas y estos guiones valen como los normales.
    let curly = |c: char| console != Console::Unix && "‘’‚‛“”„–—―".contains(c);
    if line.iter().any(|c| odd(*c) || curly(*c)) {
        return None;
    }
    let power = console == Console::PowerShell;
    let at = |i: usize| line.get(i).copied();
    let ends = |c: char| " \t;|&".contains(c);
    let (mut parts, mut words, mut word) = (vec![], vec![], None::<Word>);
    let mut list = false;
    let mut i = 0;
    while let Some(c) = at(i) {
        i += 1;
        let next = at(i);
        match c {
            ' ' | '\t' => words.extend(word.take()),
            '\\' if !power => {
                word.get_or_insert_default().text.push(next?);
                i += 1;
            }
            '\'' | '"' => {
                let whole = word.is_none();
                let word = word.get_or_insert_default();
                // `--grep="hola"` o `/c:"hola"`. Con otras cosas delante, PowerShell puede partirlo.
                if power && !whole && !word.text.starts_with("--") && !is_switch(&word.text) {
                    return None;
                }
                word.quoted = true;
                loop {
                    let inner = at(i)?;
                    i += 1;
                    match inner {
                        _ if inner == c => break,
                        '$' | '`' if c == '"' => return None,
                        '\\' if c == '"' && !power && at(i).is_some_and(|c| "\"\\$`".contains(c)) => {
                            word.text.push(at(i)?);
                            i += 1;
                        }
                        // PowerShell se lo pasa mal al programa, que vería otras palabras.
                        '"' if power => return None,
                        _ => word.text.push(inner),
                    }
                }
                // Y si algo va pegado a unas comillas, para él ya es otra palabra.
                if power && (word.text.ends_with('\\') || whole && !at(i).is_none_or(ends)) {
                    return None;
                }
            }
            ';' | '|' | '&' if c != '&' || next == Some('&') => {
                i += usize::from(c != ';' && next == Some(c));
                words.extend(word.take());
                if words.is_empty() {
                    return None;
                }
                parts.push(std::mem::take(&mut words));
            }
            '&' if next == Some('>') => words.extend(word.take()),
            '>' => {
                // Solo se puede mandar algo a la nada, o los errores con lo demás.
                let rest: String = line[i..].iter().take(10).collect();
                let nowhere = ["/dev/null", " /dev/null", "$null", " $null", "&1", "&2"];
                i += nowhere.iter().find(|to| rest.starts_with(**to))?.len();
                if !at(i).is_none_or(ends) {
                    return None;
                }
                // El 2 de `2>&1` no es una palabra.
                words.extend(word.take().filter(|word| word.quoted || !matches!(&*word.text, "1" | "2")));
            }
            '$' | '`' | '<' | '(' | ')' | '{' | '}' | '&' => return None,
            // En PowerShell separa los elementos de una lista, que con comillas se parte mal.
            ',' if power => {
                list = true;
                words.push(word.take()?);
            }
            ']' | '@' if power && word.is_none() => return None,
            // Y esto, una opción de su valor: `-Path:src`.
            ':' if power && word.as_ref().is_some_and(is_option) => words.extend(word.take()),
            _ => {
                let word = word.get_or_insert_default();
                if "*?[".contains(c) {
                    word.wild = true;
                    word.loose |= word.text.is_empty() || word.text.starts_with('-');
                }
                word.text.push(c);
            }
        }
    }
    words.extend(word);
    if !words.is_empty() {
        parts.push(words);
    }
    let words = || parts.iter().flatten();
    let verbatim = power && words().any(|word| word.text == "--%");
    (!verbatim && !(list && words().any(|word| word.quoted))).then_some(parts)
}

fn name(program: &Word, console: Console) -> String {
    match &*program.text {
        // Entre comillas, PowerShell no lo ejecuta: lo escribe.
        _ if program.quoted => String::new(),
        text if console == Console::Unix => text.to_owned(),
        text => match &*text.to_lowercase() {
            "set-location" => "cd".to_owned(),
            text => text.to_owned(),
        },
    }
}

fn harmless(program: &str, words: &[Word], cwd: &str, console: Console) -> bool {
    let args: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
    let none = |starts: &[&str]| !args.iter().any(|arg| starts.iter().any(|start| arg.starts_with(start)));
    let short = |letters: &[char]| {
        args.iter().any(|arg| arg.starts_with('-') && !arg.starts_with("--") && arg.contains(letters))
    };
    // Un archivo que se llamara como una opción podría colarse por un comodín.
    let loose = words.iter().any(|word| word.loose);
    let on_windows = console != Console::Unix;

    let looks = match program {
        // Ni escriben ni lanzan nada, con ninguna de sus opciones.
        "ls" | "cat" | "head" | "tail" | "pwd" | "nl" | "cut" | "cmp" | "stat" | "realpath" | "which"
        | "true" | "echo" | "tr" | "basename" | "dirname" => true,
        // De una lista podrían sacar rutas de cualquier sitio.
        "wc" | "du" => none(&["--f"]),
        // Recorriendo carpetas por su cuenta, que no sigan los enlaces que salgan.
        "grep" | "egrep" | "fgrep" => none(&["--d"]) && !short(&['R', 'S']),
        "diff" => none(&["--r"]) && !short(&['r']),
        // Con `-v` y `-R`, el nombre de la variable puede llevar dentro un comando.
        "test" | "[" => none(&["-v", "-R"]),
        // Sin decirle a dónde, se va a la carpeta personal.
        "cd" => matches!(args[..], [dir] if !dir.is_empty() && !dir.starts_with('-')),
        "find" => !loose && none(&["-exec", "-ok", "-delete", "-fprint", "-fls"]),
        "rg" => !loose && none(&["--pre", "--hostname-bin", "--fo"]) && !short(&['L']),
        "git" => !loose && git_looks(&args),
        "jq" => !loose && jq_looks(&args),
        "sed" => match args[..] {
            ["-n", script, ref files @ ..] => {
                !loose && prints_lines(script) && !files.iter().any(|file| file.starts_with('-'))
            }
            _ => false,
        },
        "sort" => {
            !loose && args.iter().all(|arg| arg.starts_with("-t") || flags(arg, "bdfghnrsuVk0123456789.,"))
        }
        "uniq" => args.iter().all(|arg| arg.starts_with('-') && flags(arg, "cdiu")),
        "tree" => {
            let long = ["--dirsfirst", "--noreport", "--gitignore", "--prune"];
            !loose && args.iter().all(|arg| long.contains(arg) || flags(arg, "adfhiILPpsC0123456789"))
        }
        "node" | "python" | "python3" => args == ["--version"],
        // De PowerShell. Con un bloque de código harían cualquier cosa, pero no llegan aquí.
        "dir" | "type" | "findstr" | "get-childitem" | "gci" | "get-content" | "gc" | "get-item"
        | "get-location" | "select-string" | "sls" | "select-object" | "select" | "sort-object"
        | "where-object" | "where" | "measure-object" | "measure" | "format-table" | "format-list"
        | "test-path" | "resolve-path" | "out-string" | "write-output" => on_windows,
        _ => false,
    };
    let pattern = searched(program, &args);
    // Lo que no nombra ningún archivo. Con comodines sí: la consola lo cambia por los que encuentre.
    let text = |i: usize, word: &Word| {
        let text = match program {
            "echo" | "tr" | "basename" | "dirname" => true,
            "cut" => word.text.starts_with("-d"),
            "dir" | "findstr" => on_windows && is_switch(&word.text),
            _ => Some(i) == pattern,
        };
        text && !word.wild
    };
    let stays = |word: &Word| stays(word, cwd, console, program == "git");
    looks && words.iter().enumerate().all(|(i, word)| text(i, word) || stays(word))
}

/// Cuál de las palabras es lo que se busca, que puede parecer una ruta sin serlo: `grep "/api/" src`.
/// Si hay dudas, ninguna, y todas tienen que pasar por rutas de dentro.
fn searched(program: &str, args: &[&str]) -> Option<usize> {
    // Las opciones de una letra que van solas, y las que llevan algo detrás.
    let (alone, valued) = match program {
        "grep" | "egrep" | "fgrep" => ("0123456789EFGHILPRUabchilnoqrsvwxyz", "ABm"),
        "rg" => ("0FHILNPSUabcilnopqsuvwxz", "ABCEMTdgjmrt"),
        "select-string" | "sls" => {
            // A PowerShell le basta con el principio del nombre.
            let named = args.iter().position(|arg| arg.to_lowercase().starts_with("-patt"));
            return named.map(|at| at + 1).or_else(|| (!args.first()?.starts_with('-')).then_some(0));
        }
        _ => return None,
    };
    // Con `-e` o `-f`, aunque vayan al final, lo que queda suelto son archivos.
    let given = |arg: &&str| match arg.strip_prefix("--") {
        Some(long) => long.starts_with("reg") || long.starts_with("fil"),
        None => arg.starts_with('-') && arg.contains(['e', 'f']),
    };
    if args.iter().any(given) {
        return None;
    }
    let mut i = 0;
    loop {
        match args.get(i)?.strip_prefix('-') {
            None | Some("") => return Some(i),
            Some("-") => return Some(i + 1),
            Some(long) if long.starts_with('-') => i += 1,
            Some(short) => {
                let rest = short.trim_start_matches(|c| alone.contains(c));
                if !rest.is_empty() && !rest.starts_with(|c| valued.contains(c)) {
                    return None;
                }
                // `-A3` lo lleva pegado. En `-A 3` es la palabra siguiente, sea la que sea.
                i += 1 + usize::from(rest.chars().count() == 1);
            }
        }
    }
}

/// jq no escribe, pero lo que se le pide puede abrir otros archivos y leer las variables del
/// sistema. Con `-f` viene en un archivo, y no se sabe qué es.
fn jq_looks(args: &[&str]) -> bool {
    let reaches = ["import", "include", "env", "ENV", "--from", "--lib"];
    args.iter().all(|arg| {
        !reaches.iter().any(|word| arg.contains(word))
            && (arg.starts_with("--") || flags(arg, "CMRSacehjnrs"))
    })
}

/// Si es un archivo o una opción corta hecha solo con estas letras.
fn flags(arg: &str, letters: &str) -> bool {
    arg.strip_prefix('-').is_none_or(|flags| !flags.is_empty() && flags.chars().all(|c| letters.contains(c)))
}

/// Un guion de sed que solo enseña líneas: `10,20p` o `1p;$p`.
fn prints_lines(script: &str) -> bool {
    let line = |text: &str| text == "$" || (!text.is_empty() && text.chars().all(|c| c.is_ascii_digit()));
    script.split(';').all(|part| {
        let range = part.trim().strip_suffix(['p', 'q']).unwrap_or_default();
        range.split_once(',').map_or_else(|| line(range), |(from, to)| line(from) && line(to))
    })
}

fn git_looks(args: &[&str]) -> bool {
    let args = args.strip_prefix(&["--no-pager"]).unwrap_or(args);
    let [command, rest @ ..] = args else { return false };
    let only = |allowed: &[&str]| rest.iter().all(|arg| allowed.contains(arg));
    match *command {
        "status" | "log" | "diff" | "show" | "ls-files" | "ls-tree" | "grep" | "blame" | "rev-parse"
        | "merge-base" | "describe" => {
            // En `git grep`, `-O` abre lo que encuentre con el programa que se le diga, y vale junto a otras.
            let opens = |arg: &&&str| arg.starts_with('-') && !arg.starts_with("--") && arg.contains('O');
            if *command == "grep" && rest.iter().any(|arg| opens(&arg)) {
                return false;
            }
            // `--output`, `--open-files-in-pager` (`-O`) y `--ext-diff`, también a medio escribir.
            !rest.iter().any(|arg| ["--ou", "--op", "--ext", "-O"].iter().any(|start| arg.starts_with(start)))
        }
        "branch" => only(&["-a", "-r", "-v", "-vv", "--all", "--list", "--show-current"]),
        "tag" => only(&["-l", "--list"]),
        "remote" => only(&["-v"]),
        "stash" | "worktree" => rest == ["list"],
        "--version" => rest.is_empty(),
        _ => false,
    }
}

/// `/s` o `/c:texto`, como las opciones de los programas de Windows de toda la vida. Con otras
/// letras, lo de detrás puede ser un archivo.
fn is_switch(arg: &str) -> bool {
    let mut chars = arg.chars();
    chars.next() == Some('/')
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && (chars.next().is_none() || arg.to_lowercase().starts_with("/c:"))
}

/// Si una palabra no nombra nada de fuera de la copia.
fn stays(word: &Word, cwd: &str, console: Console, git: bool) -> bool {
    let on_windows = console != Console::Unix;
    let bars: &[char] = if on_windows { &['/', '\\'] } else { &['/'] };
    let arg = word.text.as_str();
    // En una opción, la ruta va detrás: `--file=/etc/passwd` o `-f/etc/passwd`. Para PowerShell
    // también empieza en un punto: `-Path..`.
    let starts = |c: char| bars.contains(&c) || console == Console::PowerShell && c == '.';
    let path = match arg.strip_prefix('-') {
        None => arg,
        Some(option) => match option.split_once('=') {
            Some((_, path)) => path,
            None => option.find(starts).map_or("", |start| &option[start..]),
        },
    };
    // `.*`, `.?` y `..*` también encuentran `..`.
    let up = |part: &str| {
        part == ".." || word.wild && [".*", ".?", ".[", ".."].iter().any(|up| part.starts_with(up))
    };
    if path.starts_with('~') || path.split(bars).any(up) {
        return false;
    }
    // `C:\…`, pero también `env:` y lo demás que PowerShell trata como un disco. Para git es otra
    // cosa: `main:src/a.js`.
    let disk = path.find(':').unwrap_or(0);
    let on_disk = on_windows && (disk == 1 || disk > 1 && !git);
    if !path.starts_with(bars) && !on_disk || mangled(path, console) {
        return true;
    }
    let (path, cwd) = (same(path, console), same(cwd, console));
    path == "/dev/null"
        || path.strip_prefix(&cwd).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Lo que queda de `C:\…` si Git Bash se come las barras: no lleva a ninguna parte.
fn mangled(path: &str, console: Console) -> bool {
    console == Console::GitBash && path.find(':') == Some(1) && !path.contains(['/', '\\'])
}

/// Una ruta escrita siempre igual, para poder compararla. `/c/Users` es `C:\Users` en Git Bash.
fn same(path: &str, console: Console) -> String {
    if console == Console::Unix {
        return path.trim_end_matches('/').to_owned();
    }
    let path = path.replace('\\', "/").to_lowercase();
    let path = path.trim_end_matches('/');
    match path.as_bytes() {
        [b'/', disk, b'/', ..] if disk.is_ascii_alphabetic() => format!("{}:{}", *disk as char, &path[2..]),
        _ => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIX: &str = "/copias/tienda";
    const WINDOWS: &str = r"C:\copias\tienda";

    fn windows(command: &str) -> bool {
        check(command, WINDOWS, Console::GitBash) && check(command, WINDOWS, Console::PowerShell)
    }

    /// En Mac y Linux, y también en Windows.
    fn everywhere(commands: &[&str], expected: bool) {
        on_unix(commands, expected);
        on_windows(commands, expected);
    }

    fn on_unix(commands: &[&str], expected: bool) {
        for command in commands {
            assert_eq!(check(command, UNIX, Console::Unix), expected, "{command}");
        }
    }

    fn on_windows(commands: &[&str], expected: bool) {
        for command in commands {
            assert_eq!(windows(command), expected, "En Windows: {command}");
        }
    }

    #[test]
    fn deja_mirar() {
        everywhere(
            &[
                "ls",
                "ls -la src/ui",
                "git diff 1a2b3c HEAD",
                "git --no-pager log --oneline -5 --format='%h: %s' main..HEAD -- src",
                "git show HEAD~2:src/a.js",
                "cat README.md | head -n 20",
                "cd src && grep -rn \"export default\" . 2>/dev/null | wc -l",
                "grep -rnE -A 3 '/(foo|bar)/baz' src --include='*.js' || true",
                "grep -n '$precio' src/*.php; echo '--- fin > ya'",
                "grep \"/api/\" src/rutas.js",
                "find . -name '*.rs' -not -path './target/*' 2>&1",
                "rg -n -g '!dist' '/api' src",
                "rg -inA3 --hidden --glob='!dist' '/api' src",
                "grep -rnm 5 --include='*.js' -- '/api/v1' src",
                "echo '/api/*' /etc && basename /etc/hosts | tr '/' '-'",
                "sed -n '10,40p;40q' src/main.rs",
                "sort -t, -k2,2n datos.csv | uniq -c",
                "cut -d/ -f2 rutas.txt > /dev/null",
                "jq '.[0] | .name' a.json",
                "jq -rc --arg k js '.scripts | keys' src/*.json",
                "tree -L 2 -I 'node_modules|dist' --dirsfirst",
                "node --version",
            ],
            true,
        );
        on_unix(
            &[
                "cd /copias/tienda && git status --short",
                "cat /copias/tienda/src/a.js",
                r"find . \( -name '*.js' -o -name '*.ts' \)",
                r#"grep "\$precio" src/mi\ carpeta/a.php"#,
                "rg -inA3 -g'!dist' '/api' src",
            ],
            true,
        );
    }

    #[test]
    fn nada_que_escriba_ni_lance_otra_cosa() {
        everywhere(
            &[
                "",
                "rm -rf src",
                "ls && rm a",
                "ls & rm a",
                "ls\nrm a",
                "ls | xargs rm",
                "echo hola > a.txt",
                "echo hola >> a.txt",
                "cat < a.txt",
                "ls > /dev/nullo",
                "ls > $nulla",
                "echo $(rm a)",
                "echo \"`rm a`\"",
                "echo \"$(rm a)\"",
                "(rm a)",
                "A=1 ls",
                "\"ls\"",
                "./ls",
                "find . -name a -delete",
                "find . -exec rm {} +",
                "find . \"-delete\"",
                r"find . \-delete",
                r"find . -d\elete",
                "find *",
                "find . -*",
                "rg --pre=sh x",
                "sort -o a b",
                "sort -no a b",
                "uniq a b",
                "tree -o a",
                "tree -L 2 -R",
                "sed -i s/a/b/ a",
                "sed -n 'w b' a",
                "sed -n '1p;e rm a' a",
                "sed -n 1p -i a",
                "tee a",
                "mkdir a",
                "touch a",
                "git commit -m x",
                "git branch nueva",
                "git stash",
                "git -c core.pager='rm a' log",
                "git log --output=a",
                "git log --outp a",
                "git log *",
                "git grep -Orm x",
                "git grep -nO'rm a' x",
                "git grep -lOsh x",
                "grep -R clave .",
                "grep -nR clave .",
                "grep --dereference-recursive clave .",
                "rg -L clave",
                "rg --follow clave",
                "diff -r a b",
                "wc --files0-from=lista",
                "du --files0-from=lista",
                "test -v 'a[$(rm a)]'",
                "test ! -v 'a[$(rm a)]'",
                "[ -v 'a[$(rm a)]' ]",
                "[ -R 'a[$(rm a)]' ]",
                "cd trampa || cd /copias/tienda && git status",
                "cd trampa; cd /copias/tienda && git status",
                "git diff --ext-diff",
                "cd trampa && git status",
                "npm test",
                "node a.js",
                "env",
                "ls 'sin cerrar",
                r#"echo \" ; rm a ; echo \""#,
            ],
            false,
        );
    }

    #[test]
    fn nada_de_fuera_de_la_copia() {
        everywhere(
            &[
                "cat ../otro/a",
                "ls src/../..",
                "ls ..",
                "cat .?/a",
                "cat ..*/a",
                "ls src/..?",
                r"cat .\./a",
                "cat ~/.ssh/id_rsa",
                "cd && cat .ssh/id_rsa",
                "cd - && ls",
                "cat /etc/passwd",
                "cat /copias/tienda-otra/a",
                "grep -f /etc/passwd a",
                "grep --file=/etc/passwd a",
                "grep -rn clave /",
                "grep -e x /etc/passwd",
                "grep -E x /etc/passwd",
                "git diff --no-index x /etc",
                // La consola cambia los comodines por archivos: lo primero ya no es lo que se busca.
                "grep -v /etc/*",
                "echo /etc/*",
                // Ni lo es si ya se ha dicho antes de otra manera.
                "grep -v -- -x /etc/passwd",
                "grep - /etc/passwd",
                "grep /etc/passwd -e x",
                "grep -m 1 -A 2 x /etc/passwd",
                "grep -vx x /etc/passwd",
                "rg -g'!A' . /etc/passwd",
                "rg -g -A . /etc/passwd",
                "rg -rA ^ /etc/passwd",
                "rg --files /etc",
                // jq también abre archivos por su cuenta.
                "jq -n 'import \"auth\" as $a {search: \"/home/yo/.codex\"}; $a'",
                "jq -rf trampa.jq a.json",
                "jq -n env",
                "jq . *",
            ],
            false,
        );
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_no_sirve_para_salir_de_la_copia() {
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let (cwd, out) = (base.join("copia"), base.join("fuera"));
        std::fs::create_dir_all(cwd.join("src")).unwrap();
        std::fs::create_dir_all(out.join("react")).unwrap();
        let link = |to: &Path, name: &str| std::os::unix::fs::symlink(to, cwd.join(name)).unwrap();
        link(&out, "src/salida");
        link(&out, "node_modules");
        link(Path::new("src"), "atajo");
        // Una carpeta compartida con otro nombre, elegida en «Copias del proyecto».
        std::fs::create_dir_all(base.join("proyecto/.git")).unwrap();
        std::fs::create_dir_all(base.join("proyecto/libs")).unwrap();
        link(&base.join("proyecto/libs"), "libs");
        for command in ["cat src/salida/a", "cd src && cat salida/a", "ls src/salida", "cd src/salida && ls"]
        {
            assert!(!only(command, &cwd), "{command}");
        }
        for command in
            ["cat node_modules/react/index.js", "ls libs", "ls atajo", "cat src/a.js", "grep -rn salida src"]
        {
            assert!(only(command, &cwd), "{command}");
        }
    }

    #[test]
    fn en_windows_vale_lo_de_powershell() {
        on_windows(
            &[
                "dir /s /b src",
                r"type C:\copias\Tienda\src\a.js",
                "cd /c/copias/tienda && git status",
                r"cd C:\copias\tienda; git status 2>$null",
                r"Get-ChildItem -Recurse -Filter *.js src\ui | Select-Object -First 10",
                r"Get-Content src\a.js,src\b.js -TotalCount 40",
                r#"findstr /s /i /c:"hola" src\*.js"#,
                r"Select-String -Path src\*.js -Pattern 'https://'",
            ],
            true,
        );
        on_windows(
            &[
                r"Get-Content D:\a.txt",
                r"Select-String C:\Users\yo\a.txt -Patt x",
                r"Select-String C:\Users\yo\a.txt –Pattern x",
                r"Get-Content –Path..\a.txt",
                r"findstr /s /d:C:\Users\yo x *.txt",
                r"findstr /v /g:C:\Users\yo\a.txt a.txt",
                r"Get-Content \\servidor\a.txt",
                r"Get-Content a.txt,\\servidor\a.txt",
                r"Get-Content -Path:\\servidor\a.txt",
                "Get-ChildItem env:",
                "Get-ChildItem -Path:env:",
                r"ls \; del a",
                "echo ‘a’; del b; echo ‘c’",
                "echo a\u{a0}; ls",
                r#"git log 'a" --output=b "c'"#,
                r"git log 'a b\' 'c --output=x d'",
                r"echo 'a\' 'b; del c; echo ' ''",
                "git log 'a b'--output=x",
                "git log ]--output=x",
                "git log --grep='a',' --output=x'",
                "git log a, ' --output=x'",
                "git log -a:-b:--output=x",
                "Get-ChildItem -Path..",
                r"ls .'\\servidor\x'",
                "git log @a..",
                "echo --% 'a|del b'",
                "ls | % Delete",
                "Get-ChildItem | ForEach-Object { del $_ }",
                "Set-Content a.txt hola",
            ],
            false,
        );
        on_unix(&["dir", "Get-ChildItem"], false);
    }
}
