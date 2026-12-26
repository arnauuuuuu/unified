import { html, useEffect, useState } from "./vendor/preact.js";
import { api, onUpdate } from "./api.js";
import { Dialog } from "./dialogs.js";
import { LOCALE, say, t } from "./i18n.js";
import { ASKS_PASSWORD } from "./text.js";

/** Por si no se puede actualizar sola. */
const DOWNLOADS = "https://github.com/arnauuuuuu/unified/releases/latest";

const megas = new Intl.NumberFormat(LOCALE, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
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
      setStep({ at: "failed", why: say(String(problem)) });
    }
  };
  const close = () => {
    if (step.at === "downloading") api.cancelUpdate();
    onClose();
  };

  const { at, done, total, working, why } = step;
  return html`
    <${Dialog} title=${t`Hay una versión nueva de Unified`} locked=${at === "installing"} onClose=${close}>
      ${at === "offer" &&
      html`<p>${t`Es la ${release.version}; tú tienes la ${version}.`}</p>
        ${release.notes && html`<div class="notes prose" tabindex="0" dangerouslySetInnerHTML=${{ __html: release.notes }} />`}
        <p class="muted">${t`Se instala sola y Unified se vuelve a abrir. Tus encargos y tus ajustes se quedan como están.`}</p>`}
      ${at === "busy" &&
      html`<p>
        ${working > 1
          ? t`Hay varias IA trabajando. Si actualizas ahora, se paran; lo que lleven hecho se conserva.`
          : t`Hay una IA trabajando. Si actualizas ahora, se para; lo que lleve hecho se conserva.`}
      </p>`}
      ${at === "downloading" &&
      html`<p>${done ? total ? t`Descargando: ${size(done)} de ${size(total)} MB` : t`Descargando: ${size(done)} MB` : t`Descargando…`}</p>
        <progress max=${total ?? null} value=${total ? done : null} aria-label=${t`Descarga`} />`}
      ${at === "installing" &&
      html`<p>${t`Instalando la ${release.version}. Unified se cierra y se vuelve a abrir solo.`}</p>
        ${ASKS_PASSWORD && html`<p class="muted">${t`Si tu sistema te pide la contraseña, es para esto.`}</p>`}
        <progress aria-label=${t`Instalación`} />`}
      ${at === "failed" &&
      html`<p>${why}</p>
        <p>${t`Sigues con la ${version}. Puedes probar otra vez, o descargar la nueva e instalarla encima.`} <a href=${DOWNLOADS}>${t`Descargarla`}</a></p>`}
      ${at !== "installing" &&
      html`<div class="buttons end">
        <button onClick=${close}>${at === "downloading" ? t`Cancelar` : at === "failed" ? t`Cerrar` : t`Ahora no`}</button>
        ${at === "offer" && html`<button class="primary" onClick=${() => install()}>${t`Actualizar`}</button>`}
        ${at === "busy" && html`<button class="danger" onClick=${() => install(true)}>${working > 1 ? t`Pararlas y actualizar` : t`Pararla y actualizar`}</button>`}
        ${at === "failed" && html`<button class="primary" onClick=${() => install()}>${t`Probar otra vez`}</button>`}
      </div>`}
    <//>
  `;
}

/** En Ajustes: qué versión es esta y si hay otra. */
export function About({ version, release, onFind, onUpdate }) {
  const [state, setState] = useState();
  const find = async () => {
    setState(t`Buscando…`);
    try {
      setState((await onFind()) ? null : t`Ya tienes la última.`);
    } catch {
      setState(t`No se ha podido mirar. ¿Tienes conexión?`);
    }
  };
  return html`
    <fieldset>
      <legend>${t`Unified ${version}`}</legend>
      <div class="buttons">
        ${release
          ? html`<button type="button" onClick=${onUpdate}>${t`Actualizar a la ${release.version}…`}</button>`
          : html`<button type="button" disabled=${state === t`Buscando…`} onClick=${find}>${t`Buscar una versión nueva`}</button>`}
        <span class="muted" role="status">${state}</span>
      </div>
    </fieldset>
  `;
}
