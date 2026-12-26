import test from "node:test";
import assert from "node:assert/strict";
import { EN } from "../ui/en.js";
import { say } from "../ui/i18n.js";
import { engineTexts, interfaceTexts } from "./textos.mjs";

const holes = (text) => (text.match(/\{\d\}/g) ?? []).sort();

test("Todo lo que sale en la interfaz está en inglés", () => {
  assert.deepEqual(interfaceTexts().filter((key) => !EN[key]), []);
});

test("Lo que dice el motor también", () => {
  assert.deepEqual(engineTexts().filter((text) => say(text, "en") === text), []);
});

test("Las dos lenguas tienen los mismos huecos", () => {
  for (const [key, value] of Object.entries(EN)) assert.deepEqual(holes(value), holes(key), key);
});

test("Los mensajes del motor se traducen con lo que lleven dentro", () => {
  assert.equal(say("Falta instalar el programa de GPT (`codex`).", "en"), "The CLI for GPT (`codex`) is not installed.");
  assert.equal(say("Reintentando (2): el servicio no responde.", "en"), "Retrying (2): the service is not responding.");
  assert.equal(
    say("No se puede escribir /a/b.json: No space left on device (os error 28)", "en"),
    "Cannot write /a/b.json: No space left on device (os error 28)",
  );
  assert.equal(
    say("No se han podido escribir los cambios. Tu proyecto se ha quedado como estaba: git: error: Permission denied", "en"),
    "The changes could not be written. Your project is as it was: git: error: Permission denied",
  );
  assert.equal(
    say("Tu IA local no contesta en http://127.0.0.1:11434: lo decide Claude.", "en"),
    "Your local model does not answer at http://127.0.0.1:11434: Claude decides.",
  );
  assert.equal(say("Lo que diga una IA", "en"), "Lo que diga una IA");
  assert.equal(say("El mensaje está vacío.", "es"), "El mensaje está vacío.");
});
