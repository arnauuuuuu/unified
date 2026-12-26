// Los textos están escritos en español y ese texto es su clave: en inglés se busca en `en.js`.
import { EN } from "./en.js";

const stored = globalThis.localStorage;
/** Lo elegido en Ajustes: `es`, `en` o `auto`, el del sistema. */
export const choice = (() => {
  const chosen = stored?.getItem("idioma");
  if (["es", "en", "auto"].includes(chosen)) return chosen;
  // Quien ya la usaba antes de que hubiera inglés la tenía en español, y así se queda.
  const first = stored?.getItem("version") ? "es" : "auto";
  stored?.setItem("idioma", first);
  return first;
})();

const speaksSpanish = /^(es|ca|gl|eu|ast|an)\b/i.test(globalThis.navigator?.language ?? "es");
export const language = choice === "auto" ? (speaksSpanish ? "es" : "en") : choice;
/** Para fechas, números y listas. */
export const LOCALE = language === "en" ? "en-GB" : "es";

export function setLanguage(value) {
  if (value === choice) return;
  stored.setItem("idioma", value);
  // Hay textos que se calculan al cargar. Lo que hacen las IA lo lleva el motor, que no se entera.
  location.reload();
}

/** La clave de t`Lo de ${uno}` es "Lo de {0}". */
const keyOf = (strings) => strings.reduce((key, part, i) => `${key}{${i - 1}}${part}`);
const HOLE = /\{(\d)\}/;

/** Un texto. */
export const t = (strings, ...values) => tt(strings, ...values).join("");

/** Un texto con algo que no lo es dentro: devuelve los trozos. */
export function tt(strings, ...values) {
  const key = keyOf(strings);
  const translated = (language === "en" && EN[key]) || key;
  return translated.split(HOLE).map((part, i) => (i % 2 ? values[part] : part));
}

const escape = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
let patterns;

/** Lo que dice el motor, que lo cuenta siempre en español. Lo que no conozca se queda como está. */
export function say(text, to = language) {
  if (to !== "en" || !text) return text;
  patterns ??= Object.entries(EN)
    .filter(([key]) => HOLE.test(key))
    // Primero las que más concretan.
    .sort(([a], [b]) => b.replace(/\{\d\}/g, "").length - a.replace(/\{\d\}/g, "").length)
    .map(([key, value]) => {
      const parts = key.split(HOLE);
      return { found: new RegExp(`^${parts.map((part, i) => (i % 2 ? "([^]+?)" : escape(part))).join("")}$`), order: parts.filter((_, i) => i % 2), value };
    });
  const whole = (piece) => {
    if (EN[piece]) return EN[piece];
    for (const { found, order, value } of patterns) {
      const match = piece.match(found);
      if (match) return value.replace(/\{(\d)\}/g, (_, n) => EN[match[order.indexOf(n) + 1]] ?? match[order.indexOf(n) + 1]);
    }
  };
  const all = whole(text);
  if (all) return all;
  // «Qué ha pasado: por qué: por qué». La causa puede ser de otro programa y venir en inglés.
  const at = text.indexOf(": ");
  if (at < 0) return text;
  const [head, tail] = [text.slice(0, at), text.slice(at + 2)];
  return `${whole(head) ?? head}: ${say(tail, to)}`;
}
