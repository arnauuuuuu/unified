import { createContext, html, useContext, useEffect, useLayoutEffect, useRef, useState } from "./vendor/preact.js";
import { api } from "./api.js";
import { say, t } from "./i18n.js";
import { Icon } from "./icons.js";
import { Appearance } from "./panel.js";
import { Model } from "./model.js";
import { AGENTS, NAME, registerLocals, SETUP, plural } from "./text.js";

/** El aviso que haya. Un diálogo tapa lo de fuera, así que mientras está abierto lo enseña él. */
export const Notice = createContext(null);

/** Desde dónde se abrió, para volver ahí al cerrar. */
let opener = null;
const goBack = () => {
  if (document.querySelector("dialog[open]") || document.activeElement !== document.body) return;
  (opener?.isConnected ? opener : document.querySelector(".composer textarea"))?.focus();
};

/** Con `locked` no se puede cerrar. */
export function Dialog({ title, onClose, wide, locked, actions, children }) {
  const ref = useRef();
  const notice = useContext(Notice);
  useLayoutEffect(() => {
    const from = document.activeElement;
    if (from !== document.body && !from.closest("dialog")) opener = from;
    ref.current.showModal();
    // Al propio diálogo, y no a su primer botón: un Intro de más no pulsa nada.
    ref.current.focus();
    return () => setTimeout(goBack);
  }, []);
  const onBackdrop = (event) => event.target === ref.current && !locked && ref.current.close();
  const onCancel = (event) => locked && event.preventDefault();
  return html`
    <dialog ref=${ref} class=${wide ? "wide" : ""} aria-label=${title} onClose=${onClose} onCancel=${onCancel} onMouseDown=${onBackdrop}>
      <div class="sheet">
        <header>
          <h2>${title}</h2>
          ${actions}
          ${!locked && html`<button class="quiet" aria-label=${t`Cerrar`} onClick=${() => ref.current.close()}>${Icon.close}</button>`}
        </header>
        ${children}
      </div>
      ${notice}
    </dialog>
  `;
}

export function Confirm({ title, text, action, onConfirm, onClose }) {
  return html`
    <${Dialog} title=${title} onClose=${onClose}>
      <p>${text}</p>
      <div class="buttons end">
        <button onClick=${onClose}>${t`Cancelar`}</button>
        <button class="danger" onClick=${() => (onClose(), onConfirm())}>${action}</button>
      </div>
    <//>
  `;
}

const STATUS = { added: t`nuevo`, deleted: t`borrado`, renamed: t`movido`, modified: "" };

/** Cambios de una IA, archivo por archivo. */
export function Diff({ title, load, actions, onClose }) {
  const [files, setFiles] = useState();
  const [error, setError] = useState();
  useEffect(() => void load().then(setFiles, (e) => setError(say(String(e)))), []);
  const body = useRef();
  const jump = (index) => body.current.children[index].scrollIntoView({ block: "start" });
  return html`
    <${Dialog} title=${title} onClose=${onClose} wide actions=${files?.length > 0 && actions}>
      ${error && html`<p class="notice">${error}</p>`}
      ${!files && !error && html`<p class="notice">${t`Cargando los cambios…`}</p>`}
      ${files?.length === 0 && html`<p class="notice">${t`No hay cambios.`}</p>`}
      ${files?.length > 0 && html`<div class="diff">
        <nav aria-label=${t`Archivos`}>
          ${files.map(
            (file, index) => html`<button class="quiet" title=${file.path} onClick=${() => jump(index)}>
              <span class="path">${file.path}</span><${Count} ...${file} />
            </button>`,
          )}
        </nav>
        <div class="files" ref=${body} tabindex="0">${files.map((file) => html`<${File} ...${file} />`)}</div>
      </div>`}
    <//>
  `;
}

const Count = ({ added, removed, binary }) =>
  !binary && html`<span class="count"><span class="added">+${added}</span> <span class="removed">−${removed}</span></span>`;

/** Un cambio puede tener cien mil líneas: se dibujan a trozos, según se va llegando a ellos. */
const PIECE = 200;

function Lines({ lines }) {
  const ref = useRef();
  const [near, setNear] = useState(false);
  useEffect(() => {
    const seen = new IntersectionObserver(([found]) => found.isIntersecting && setNear(true), { rootMargin: "1200px" });
    seen.observe(ref.current);
    return () => seen.disconnect();
  }, []);
  if (!near) return html`<div class="later" ref=${ref} style=${{ height: `${lines.length * 20}px` }} />`;
  return html`<div class="piece" ref=${ref}>
    ${lines.map(({ kind, old, new: now, text }) =>
      kind === "@"
        ? html`<div class="hunk">${text}</div>`
        : html`<div class=${kind === "+" ? "plus" : kind === "-" ? "minus" : ""}>
            <span class="n">${old}</span><span class="n">${now}</span><span class="sign">${kind}</span><span class="code">${text}</span>
          </div>`,
    )}
  </div>`;
}

export function File({ path, old_path, status, added, removed, binary, lines, truncated }) {
  const word = STATUS[status];
  return html`
    <section class="file">
      <h3>
        <span class="path">${old_path ? `${old_path} → ${path}` : path}</span>
        ${word && html`<span class="tag">${word}</span>`}
        <${Count} ...${{ added, removed, binary }} />
      </h3>
      ${binary && html`<p class="notice">${t`No es texto o es muy grande: no se puede enseñar aquí.`}</p>`}
      ${!binary && !lines.length && html`<p class="notice">${t`Sin cambios en el contenido.`}</p>`}
      <div class="lines">
        ${Array.from({ length: Math.ceil(lines.length / PIECE) }, (_, i) =>
          html`<${Lines} key=${i} lines=${lines.slice(i * PIECE, (i + 1) * PIECE)} />`)}
      </div>
      ${truncated && html`<p class="notice">${t`El cambio sigue, pero es demasiado largo para enseñarlo entero.`}</p>`}
    </section>
  `;
}

const toLines = (text) => text.split("\n").map((line) => line.trim()).filter(Boolean);

export function Settings({ settings, tools, models, about, onSave, onClose, appearance }) {
  const [visual, setVisual] = useState(appearance);
  const [draft, setDraft] = useState(() => ({
    ...settings,
    ...Object.fromEntries(AGENTS.filter((agent) => settings[agent]).map((agent) => [agent, { ...settings[agent], strengths: say(settings[agent].strengths) }])),
  }));
  const [lists, setLists] = useState({ copy: settings.copy.join("\n"), link: settings.link.join("\n") });
  const set = (patch) => setDraft((old) => ({ ...old, ...patch }));
  const setAgent = (agent, patch) => setDraft((old) => ({ ...old, [agent]: { ...old[agent], ...patch } }));
  const { team } = draft;
  registerLocals(draft);
  const available = AGENTS.filter((key) => !key.startsWith("local") || key === "local1" || key === "local2" || draft[key]);
  const addLocal = () => {
    let n = 3;
    while (draft["local" + n]) n++;
    const key = "local" + n;
    set({ [key]: { strengths: t`Leer y editar texto y ejecutar pruebas con permiso.`, model: null, endpoint: null }, team: [...team, key] });
  };
  const toggle = (agent) =>
    set({ team: available.filter((other) => (other === agent ? !team.includes(agent) : team.includes(other))) });
  const submit = async (event) => {
    event.preventDefault();
    if (await onSave({ ...draft, copy: toLines(lists.copy), link: toLines(lists.link) }, visual)) onClose();
  };
  const agentFields = (agent) => html`
    <fieldset class=${agent} key=${agent}>
      <legend>${NAME[agent]}</legend>
      ${SETUP[agent].guard && html`<p>${SETUP[agent].guard}</p>`}
      <label>
        ${t`Se le da mejor`}
        <textarea rows="4" value=${draft[agent].strengths} onInput=${(e) => setAgent(agent, { strengths: e.target.value })} />
      </label>
      ${agent.startsWith("local")
        ? html`<${Worker} chosen=${draft[agent]} change=${(patch) => setAgent(agent, patch)} />`
        : models[agent]?.list.length
        ? html`<${Model} ...${{ agent, models: models[agent] }} chosen=${draft[agent]} onChange=${(change) => setAgent(agent, change)} />`
        : html`<label>
            ${t`Modelo`}
            <input value=${draft[agent].model ?? ""} placeholder=${t`El que tengas puesto en ${SETUP[agent].program}`} spellcheck="false"
              onInput=${(e) => setAgent(agent, { model: e.target.value.trim() || null })} />
          </label>`}
      ${!agent.startsWith("local") && html`<label>
        ${t`Ruta del programa`}
        <input value=${draft[agent].program ?? ""} placeholder=${tools?.[agent]?.program ?? t`Se busca sola`} spellcheck="false"
          onInput=${(e) => setAgent(agent, { program: e.target.value.trim() || null })} />
      </label>`}
    </fieldset>
  `;
  return html`
    <${Dialog} title=${t`Ajustes`} onClose=${onClose}>
      <form onSubmit=${submit}>
        <${Appearance} value=${visual} change=${setVisual} />
        <fieldset>
          <legend>${t`Tus IA`}</legend>
          <p>${t`Las seis primeras usan tu cuenta. Para trabajar en tu PC, activa una IA local o añade otra.`}</p>
          <div class="chips">
            ${available.map(
              (agent) => html`<label class=${agent}>
                <input type="checkbox" checked=${team.includes(agent)} disabled=${team.length === 1 && team[0] === agent} onChange=${() => toggle(agent)} />
                <span>${NAME[agent]}</span>
              </label>`,
            )}
          </div>
          <button type="button" class="link add-local" onClick=${addLocal}>${t`+ Añadir IA local`}</button>
        </fieldset>
        <div class="pair">${team.map(agentFields)}</div>
        ${team.length > 1 &&
        html`<fieldset>
          <legend>${t`Reparto`}</legend>
          <label class="inline">
            ${t`Lo propone`}
            <select value=${team.includes(draft.planner) ? draft.planner : team[0]} onChange=${(e) => set({ planner: e.target.value })}>
              ${team.map((agent) => html`<option value=${agent}>${NAME[agent]}</option>`)}
            </select>
          </label>
          <label class="inline">
            <input type="checkbox" checked=${draft.confirm_plan} onChange=${(e) => set({ confirm_plan: e.target.checked })} />
            ${t`Enseñármelo antes de empezar`}
          </label>
          <${LocalAi} local=${draft.local} onChange=${(local) => set({ local })} />
        </fieldset>`}
        <fieldset>
          <legend>${t`Lo que git ignora`}</legend>
          <p>${t`Estos son los extras propuestos para nuevos proyectos. Puedes cambiarlos en «Copias del proyecto». Escribe una ruta por línea.`}</p>
          <div class="pair">
            <label>
              ${t`Archivos que se copian`}
              <textarea rows="3" spellcheck="false" value=${lists.copy} onInput=${(e) => setLists({ ...lists, copy: e.target.value })} />
            </label>
            <label>
              ${t`Carpetas que se comparten`}
              <textarea rows="3" spellcheck="false" value=${lists.link} onInput=${(e) => setLists({ ...lists, link: e.target.value })} />
            </label>
          </div>
        </fieldset>
        ${about}
        <div class="buttons end">
          <button type="button" onClick=${onClose}>${t`Cancelar`}</button>
          <button class="primary">${t`Guardar`}</button>
        </div>
      </form>
    <//>
  `;
}

function Worker({ chosen, change }) {
  const [server, setServer] = useState(["http://127.0.0.1:11434", "http://127.0.0.1:1234"].includes(chosen.endpoint) ? "" : chosen.endpoint ?? "");
  const [attempt, refresh] = useState(0);
  const [found, setFound] = useState(null);
  useEffect(() => {
    let active = true;
    setFound(null);
    const timer = setTimeout(async () => {
      const models = await api.localModels(server || null).catch(() => []);
      if (active) setFound(models);
    }, server ? 400 : 0);
    return () => { active = false; clearTimeout(timer); };
  }, [server, attempt]);
  const options = [...(found ?? [])];
  const selected = chosen.endpoint && { url: chosen.endpoint, model: chosen.model };
  const id = (item) => JSON.stringify([item.url, item.model]);
  if (selected && !options.some((item) => id(item) === id(selected))) options.unshift(selected);
  return html`<p>${t`Abre Ollama o LM Studio. Puede editar su copia. Cada comando necesita tu autorización.`}</p>
    <label>${t`Servidor opcional`}
      <input placeholder=${t`Automático · Ollama y LM Studio`} value=${server}
        onInput=${(e) => { setServer(e.target.value.trim()); change({ endpoint: null, model: null }); }} />
    </label>
    <label>${t`Modelo local`}
      <select required value=${selected ? id(selected) : ""} onChange=${(e) => {
        const item = options.find((one) => id(one) === e.target.value);
        change({ endpoint: item?.url ?? null, model: item?.model ?? null });
      }}>
        <option value="">${!found ? t`Buscando…` : found.length ? t`Elige un modelo` : t`Sin modelos disponibles`}</option>
        ${options.map((item) => html`<option value=${id(item)}>${item.model} · ${item.url}</option>`)}
      </select>
    </label>
    <button type="button" class="link" onClick=${() => refresh(attempt + 1)}>${t`Volver a buscar`}</button>`;
}

/** Quién dice si merece la pena repartir: quien reparte o, sin gastar uso, una IA de casa. */
function LocalAi({ local, onChange }) {
  const [url, setUrl] = useState(null);
  const [found, setFound] = useState();
  useEffect(() => {
    let current = true;
    setFound(undefined);
    // Con un respiro, para no preguntar a cada letra que se escribe.
    const timer = setTimeout(() => api.localModels(url).then((models) => current && setFound(models)), url === null ? 0 : 500);
    return () => ((current = false), clearTimeout(timer));
  }, [url]);

  const id = (one) => `${one.model} ${one.url}`;
  const models = found ?? [];
  const all = local && !models.some((one) => id(one) === id(local)) ? [local, ...models] : models;
  const pick = (event) => onChange(all.find((one) => id(one) === event.target.value) ?? null);
  const hint = !found
    ? t`Buscando…`
    : url && !models.length
      ? t`En esa dirección no contesta nadie.`
      : models.length || local
        ? t`Lo dice sin gastar uso de ninguna cuenta. Si no contesta, lo dice quien reparte.`
        : t`También puede decirlo una IA de tu ordenador, sin gastar uso: abre Ollama o LM Studio con algún modelo.`;
  return html`
    <div class="local">
      <label class="inline">
        ${t`Si merece la pena repartir, lo dice`}
        <select value=${local ? id(local) : ""} onChange=${pick}>
          <option value="">${t`Quien reparte`}</option>
          ${all.map((one) => html`<option value=${id(one)}>${t`${one.model}, en ${one.url.includes("127.0.0.1") ? t`este ordenador` : one.url.split("://").pop()}`}</option>`)}
        </select>
        ${url === null && html`<button type="button" class="link" onClick=${() => setUrl("")}>${t`Está en otro ordenador`}</button>`}
      </label>
      ${url !== null && html`<label class="inline">
        ${t`Su dirección`}
        <input value=${url} placeholder="192.168.1.20:11434" spellcheck="false" onInput=${(e) => setUrl(e.target.value.trim())} />
      </label>`}
      <p>${hint}</p>
    </div>
  `;
}

/** El perfil se muestra al enviar el primer encargo de una carpeta. */
export function Copies({ project, settings, sending, onSave, onClose }) {
  const [profile, setProfile] = useState(settings.profiles?.[project.path] ?? settings);
  const [error, setError] = useState();
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      await onSave({ copy: toLines(profile.copy.join("\n")), link: toLines(profile.link.join("\n")) });
    } catch (e) {
      setError(say(String(e)));
    } finally {
      setBusy(false);
    }
  };
  return html`<${Dialog} title=${t`Copias de ${project.name}`} onClose=${onClose} locked=${busy}>
    <p>${t`Estos extras llegarán a las copias nuevas. Las que ya existen conservan sus ajustes.`}</p>
    <div class="buttons">
      <button onClick=${() => setProfile({ copy: [], link: [] })}>${t`Sin extras`}</button>
      <button onClick=${() => setProfile(settings)}>${t`Usar ajustes generales`}</button>
    </div>
    <label>${t`Archivos que se copian`}
      <textarea rows="3" spellcheck="false" value=${profile.copy.join("\n")} placeholder=${t`Ninguno`}
        onInput=${(e) => setProfile({ ...profile, copy: e.target.value.split("\n") })} />
    </label>
    <label>${t`Carpetas que se comparten`}
      <textarea rows="3" spellcheck="false" value=${profile.link.join("\n")} placeholder=${t`Ninguna`}
        onInput=${(e) => setProfile({ ...profile, link: e.target.value.split("\n") })} />
    </label>
    <p>${t`Usa una ruta por línea. Compartir una carpeta permite modificar el original. «Sin extras» mantiene los archivos versionados y no limita lo que cada programa puede leer fuera de su copia.`}</p>
    ${error && html`<p class="removed" role="alert">${error}</p>`}
    <div class="buttons end">
      <button disabled=${busy} onClick=${onClose}>${t`Cancelar`}</button>
      <button disabled=${busy} class="primary" onClick=${save}>${sending ? t`Guardar y enviar` : t`Guardar para este proyecto`}</button>
    </div>
  <//>`;
}

export function Handoff({ from, to, changes, onClose, onStart }) {
  const [error, setError] = useState();
  const [busy, setBusy] = useState(false);
  const start = async (include) => {
    setBusy(true);
    try {
      await onStart(include);
      onClose();
    } catch (e) {
      setError(say(String(e)));
    } finally {
      setBusy(false);
    }
  };
  return html`<${Dialog} title=${t`Pasárselo a ${NAME[to]}`} onClose=${onClose} locked=${busy}>
    <p>${t`${NAME[from]} dejó estos cambios. Puedes juntarlos con la copia de ${NAME[to]} o pasarle solo el encargo. La copia de ${NAME[from]} se conserva.`}</p>
    <ul class="handoff-files">${changes.map((file) => html`<li><code>${file.path}</code> <${Count} ...${file} /></li>`)}</ul>
    ${error && html`<p class="removed" role="alert">${error}</p>`}
    <div class="buttons end">
      <button disabled=${busy} onClick=${() => start(false)}>${t`Solo el encargo`}</button>
      <button class="primary" disabled=${busy} onClick=${() => start(true)}>${t`Continuar con los archivos`}</button>
    </div>
  <//>`;
}
