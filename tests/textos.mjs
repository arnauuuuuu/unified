// Saca de la interfaz los textos que se traducen, tal como se buscan en `ui/en.js`.
import { readFileSync, readdirSync } from "node:fs";

const ui = new URL("../ui/", import.meta.url);

export function interfaceTexts() {
  const keys = new Set();
  for (const name of readdirSync(ui)) {
    if (name.endsWith(".js") && !["en.js", "i18n.js"].includes(name)) collect(readFileSync(new URL(name, ui), "utf8"), keys);
  }
  return [...keys];
}

function collect(code, keys) {
  for (const { index, 0: start } of code.matchAll(/(?<![\w$.])tt?`/g)) keys.add(read(code, index + start.length));
}

/** Lee una plantilla desde dentro. Lo que lleve entre llaves es un hueco. */
function read(code, at) {
  let [key, holes] = ["", 0];
  while (code[at] !== "`") {
    if (code.startsWith("${", at)) {
      at = skip(code, at + 2);
      key += `{${holes++}}`;
    } else if (code[at] === "\\") {
      key += code[at + 1];
      at += 2;
    } else key += code[at++];
  }
  return key;
}

function skip(code, at) {
  for (let depth = 0; ; at++) {
    if (code[at] === "`") {
      for (at++; code[at] !== "`"; ) at = code.startsWith("${", at) ? skip(code, at + 2) : at + 1;
    } else if (code[at] === "{") depth++;
    else if (code[at] === "}" && !depth--) return at + 1;
  }
}

/** Lo que va dirigido a las IA o a la consola, y no al usuario. */
const INTERNAL = /prompts\.rs$|gate\.rs$/;
const NOT_SHOWN = [
  /^unified: /,
  /^Eso aquí no está permitido/,
  /^(ruta|archivo|carpeta|copia|espejo) sin carpeta$|^carpeta fuera del repositorio$|^entrada perdida$|^respuesta a medias$/,
  /^git no ha devuelto la fusión$/,
  // La IA local: van dentro de otro mensaje.
  /^(ha dado este error|no ha contestado lo que|ha elegido a una)|^Tu IA local \{0\}|^\{0\} en \{1\}$/,
];

/** Lo que el motor le dice al usuario: los errores y los avisos. */
export function engineTexts() {
  const root = new URL("../", import.meta.url);
  const files = ["core/src/", "app/src/"].flatMap((dir) =>
    readdirSync(new URL(dir, root), { recursive: true }).map((name) => dir + name),
  );
  const says =
    /(?:(?:ensure!|bail!|anyhow!|context|Err|say)\([^;"]*?(?:"[^"]*"[^;"]*?){0,1}|const [A-Z_]+: &str =\s*|text: |warnings\.push\(format!\(\s*|Notice\(format!\(\s*)"((?:[^"\\]|\\[^])*)"/g;
  const texts = new Set();
  for (const file of files) {
    if (!file.endsWith(".rs") || INTERNAL.test(file)) continue;
    const code = readFileSync(new URL(file, root), "utf8").split("#[cfg(test)]\nmod tests")[0];
    for (const [, found] of code.matchAll(says)) {
      let holes = 0;
      const text = found
        .replace(/\\\n\s*/g, "")
        .replace(/\\n/g, "\n")
        .replace(/\\"/g, '"')
        .replace(/\{[\w:#?]*\}/g, () => `{${holes++}}`);
      // Una frase, y no un nombre o una orden.
      if (!/^[{`]?[\p{L}\d}`]+ .*\p{L}/u.test(text) || NOT_SHOWN.some((not) => not.test(text))) continue;
      texts.add(text);
    }
  }
  return [...texts];
}
