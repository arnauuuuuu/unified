import { html, useEffect, useState } from "./vendor/preact.js";
import { api, onUpdate } from "./api.js";
import { Dialog } from "./dialogs.js";
import { ASKS_PASSWORD } from "./text.js";

/** Por si no se puede actualizar sola. */
const DOWNLOADS = "https://github.com/arnauuuuuu/unified/releases/latest";

const megas = new Intl.NumberFormat("es", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const size = (bytes) => megas.format(bytes / 1e6);

/** Ofrece una versión nueva, la descarga y la instala. Al acabar, Unified se abre solo. */
export function Update({ release, version, onClose }) {
  const [step, setStep] = useState({ at: "offer" });
  useEffect(() => {
    const listening = onUpdate((news) => setStep(news.installing ? { at: "installing" } : { at: "downloading", ...news }));
    return () => listening.then((stop) => stop());
  }, []);

  const install = async (stop = false) => {
    setStep({ at: "downloading" });
    try {
      const { busy } = await api.installUpdate(stop);
      if (busy) setStep({ at: "busy", working: busy });
    } catch (problem) {
      setStep({ at: "failed", why: String(problem) });
    }
  };
  const close = () => {
    if (step.at === "downloading") api.cancelUpdate();
    onClose();
  };

  const { at, done, total, working, why } = step;
  return html`
    <${Dialog} title="Hay una versión nueva de Unified" locked=${at === "installing"} onClose=${close}>
      ${at === "offer" &&
      html`<p>Es la ${release.version}; tú tienes la ${version}.</p>
        ${release.notes && html`<div class="notes prose" tabindex="0" dangerouslySetInnerHTML=${{ __html: release.notes }} />`}
        <p class="muted">Se instala sola y Unified se vuelve a abrir. Tus encargos y tus ajustes se quedan como están.</p>`}
      ${at === "busy" &&
      html`<p>
        ${working > 1
          ? "Hay varias IA trabajando. Si actualizas ahora, se paran; lo que lleven hecho se conserva."
          : "Hay una IA trabajando. Si actualizas ahora, se para; lo que lleve hecho se conserva."}
      </p>`}
      ${at === "downloading" &&
      html`<p>${done ? `Descargando: ${size(done)}${total ? ` de ${size(total)}` : ""} MB` : "Descargando…"}</p>
        <progress max=${total ?? null} value=${total ? done : null} aria-label="Descarga" />`}
      ${at === "installing" &&
      html`<p>Instalando la ${release.version}. Unified se cierra y se vuelve a abrir solo.</p>
        ${ASKS_PASSWORD && html`<p class="muted">Si tu sistema te pide la contraseña, es para esto.</p>`}
        <progress aria-label="Instalación" />`}
      ${at === "failed" &&
      html`<p>${why}</p>
        <p>Sigues con la ${version}. Puedes probar otra vez, o <a href=${DOWNLOADS}>descargar la nueva</a> e instalarla encima.</p>`}
      ${at !== "installing" &&
      html`<div class="buttons end">
        <button onClick=${close}>${at === "downloading" ? "Cancelar" : at === "failed" ? "Cerrar" : "Ahora no"}</button>
        ${at === "offer" && html`<button class="primary" onClick=${() => install()}>Actualizar</button>`}
        ${at === "busy" && html`<button class="danger" onClick=${() => install(true)}>${working > 1 ? "Pararlas" : "Pararla"} y actualizar</button>`}
        ${at === "failed" && html`<button class="primary" onClick=${() => install()}>Probar otra vez</button>`}
      </div>`}
    <//>
  `;
}

/** En Ajustes: qué versión es esta y si hay otra. */
export function About({ version, release, onFind, onUpdate }) {
  const [state, setState] = useState();
  const find = async () => {
    setState("Buscando…");
    try {
      setState((await onFind()) ? null : "Ya tienes la última.");
    } catch {
      setState("No se ha podido mirar. ¿Tienes conexión?");
    }
  };
  return html`
    <fieldset>
      <legend>Unified ${version}</legend>
      <div class="buttons">
        ${release
          ? html`<button type="button" onClick=${onUpdate}>Actualizar a la ${release.version}…</button>`
          : html`<button type="button" disabled=${state === "Buscando…"} onClick=${find}>Buscar una versión nueva</button>`}
        <span class="muted" role="status">${state}</span>
      </div>
    </fieldset>
  `;
}
