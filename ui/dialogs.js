import { html, useEffect, useLayoutEffect, useRef, useState } from "./vendor/preact.js";
import { api } from "./api.js";
import { Icon } from "./icons.js";
import { Appearance } from "./panel.js";
import { Model } from "./model.js";
import { AGENTS, NAME, registerLocals, SETUP, plural } from "./text.js";

/** Con `locked` no se puede cerrar. */
export function Dialog({ title, onClose, wide, locked, actions, children }) {
  const ref = useRef();
  useLayoutEffect(() => {
    ref.current.showModal();
    // Al propio diálogo, y no a su primer botón: un Intro de más no pulsa nada.
    ref.current.focus();
  }, []);
  const onBackdrop = (event) => event.target === ref.current && !locked && ref.current.close();
  const onCancel = (event) => locked && event.preventDefault();
  return html`
    <dialog ref=${ref} class=${wide ? "wide" : ""} aria-label=${title} onClose=${onClose} onCancel=${onCancel} onMouseDown=${onBackdrop}>
      <div class="sheet">
        <header>
          <h2>${title}</h2>
          ${actions}
          ${!locked && html`<button class="quiet" aria-label="Cerrar" onClick=${() => ref.current.close()}>${Icon.close}</button>`}
        </header>
        ${children}
      </div>
    </dialog>
  `;
}

export function Confirm({ title, text, action, onConfirm, onClose }) {
  return html`
    <${Dialog} title=${title} onClose=${onClose}>
      <p>${text}</p>
      <div class="buttons end">
        <button onClick=${onClose}>Cancelar</button>
        <button class="danger" onClick=${() => (onClose(), onConfirm())}>${action}</button>
      </div>
    <//>
  `;
}

const STATUS = { added: "nuevo", deleted: "borrado", renamed: "movido", modified: "" };

/** Cambios de una IA, archivo por archivo. */
export function Diff({ title, load, actions, onClose }) {
  const [files, setFiles] = useState();
  const [error, setError] = useState();
  useEffect(() => void load().then(setFiles, (e) => setError(String(e))), []);
  const body = useRef();
  const jump = (index) => body.current.children[index].scrollIntoView({ block: "start" });
  return html`
    <${Dialog} title=${title} onClose=${onClose} wide actions=${files?.length > 0 && actions}>
      ${error && html`<p class="notice">${error}</p>`}
      ${!files && !error && html`<p class="notice">Cargando los cambios…</p>`}
      ${files?.length === 0 && html`<p class="notice">No hay cambios.</p>`}
      ${files?.length > 0 && html`<div class="diff">
        <nav aria-label="Archivos">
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

export function File({ path, old_path, status, added, removed, binary, lines, truncated }) {
  const word = STATUS[status];
  return html`
    <section class="file">
      <h3>
        <span class="path">${old_path ? `${old_path} → ${path}` : path}</span>
        ${word && html`<span class="tag">${word}</span>`}
        <${Count} ...${{ added, removed, binary }} />
      </h3>
      ${binary && html`<p class="notice">No es texto o es muy grande: no se puede enseñar aquí.</p>`}
      ${!binary && !lines.length && html`<p class="notice">Sin cambios en el contenido.</p>`}
      <div class="lines">
        ${lines.map((line) =>
          line.kind === "@"
            ? html`<div class="hunk">${line.text}</div>`
            : html`<div class=${line.kind === "+" ? "plus" : line.kind === "-" ? "minus" : ""}>
                <span class="n">${line.old}</span><span class="n">${line.new}</span><span class="code">${line.kind} ${line.text}</span>
              </div>`,
        )}
      </div>
      ${truncated && html`<p class="notice">El cambio sigue, pero es demasiado largo para enseñarlo entero.</p>`}
    </section>
  `;
}

const toLines = (text) => text.split("\n").map((line) => line.trim()).filter(Boolean);

export function Settings({ settings, tools, models, about, onSave, onClose, appearance }) {
  const [visual, setVisual] = useState(appearance);
  const [draft, setDraft] = useState(settings);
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
    set({ [key]: { strengths: "Leer y editar texto y ejecutar pruebas con permiso.", model: null, endpoint: null }, team: [...team, key] });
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
        Se le da mejor
        <textarea rows="4" value=${draft[agent].strengths} onInput=${(e) => setAgent(agent, { strengths: e.target.value })} />
      </label>
      ${agent.startsWith("local")
        ? html`<${Worker} chosen=${draft[agent]} change=${(patch) => setAgent(agent, patch)} />`
        : models[agent]?.list.length
        ? html`<${Model} ...${{ agent, models: models[agent] }} chosen=${draft[agent]} onChange=${(change) => setAgent(agent, change)} />`
        : html`<label>
            Modelo
            <input value=${draft[agent].model ?? ""} placeholder="El que tengas puesto en ${SETUP[agent].program}" spellcheck="false"
              onInput=${(e) => setAgent(agent, { model: e.target.value.trim() || null })} />
          </label>`}
      ${!agent.startsWith("local") && html`<label>
        Ruta del programa
        <input value=${draft[agent].program ?? ""} placeholder=${tools?.[agent]?.program ?? "Se busca sola"} spellcheck="false"
          onInput=${(e) => setAgent(agent, { program: e.target.value.trim() || null })} />
      </label>`}
    </fieldset>
  `;
  return html`
    <${Dialog} title="Ajustes" onClose=${onClose}>
      <form onSubmit=${submit}>
        <${Appearance} value=${visual} change=${setVisual} />
        <fieldset>
          <legend>Tus IA</legend>
          <p>Las seis primeras usan tu cuenta. Para trabajar en tu PC, activa una IA local o añade otra.</p>
          <div class="chips">
            ${available.map(
              (agent) => html`<label class=${agent}>
                <input type="checkbox" checked=${team.includes(agent)} disabled=${team.length === 1 && team[0] === agent} onChange=${() => toggle(agent)} />
                <span>${NAME[agent]}</span>
              </label>`,
            )}
          </div>
          <button type="button" class="link add-local" onClick=${addLocal}>+ Añadir IA local</button>
        </fieldset>
        <div class="pair">${team.map(agentFields)}</div>
        ${team.length > 1 &&
        html`<fieldset>
          <legend>Reparto</legend>
          <label class="inline">
            Lo propone
            <select value=${team.includes(draft.planner) ? draft.planner : team[0]} onChange=${(e) => set({ planner: e.target.value })}>
              ${team.map((agent) => html`<option value=${agent}>${NAME[agent]}</option>`)}
            </select>
          </label>
          <label class="inline">
            <input type="checkbox" checked=${draft.confirm_plan} onChange=${(e) => set({ confirm_plan: e.target.checked })} />
            Enseñármelo antes de empezar
          </label>
          <${LocalAi} local=${draft.local} onChange=${(local) => set({ local })} />
        </fieldset>`}
        <fieldset>
          <legend>Lo que git ignora</legend>
          <p>Estos son los extras propuestos para nuevos proyectos. Puedes cambiarlos en «Copias del proyecto». Escribe una ruta por línea.</p>
          <div class="pair">
            <label>
              Archivos que se copian
              <textarea rows="3" spellcheck="false" value=${lists.copy} onInput=${(e) => setLists({ ...lists, copy: e.target.value })} />
            </label>
            <label>
              Carpetas que se comparten
              <textarea rows="3" spellcheck="false" value=${lists.link} onInput=${(e) => setLists({ ...lists, link: e.target.value })} />
            </label>
          </div>
        </fieldset>
        ${about}
        <div class="buttons end">
          <button type="button" onClick=${onClose}>Cancelar</button>
          <button class="primary">Guardar</button>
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
  return html`<p>Abre Ollama o LM Studio. Puede editar su copia. Cada comando necesita tu autorización.</p>
    <label>Servidor opcional
      <input placeholder="Automático · Ollama y LM Studio" value=${server}
        onInput=${(e) => { setServer(e.target.value.trim()); change({ endpoint: null, model: null }); }} />
    </label>
    <label>Modelo local
      <select required value=${selected ? id(selected) : ""} onChange=${(e) => {
        const item = options.find((one) => id(one) === e.target.value);
        change({ endpoint: item?.url ?? null, model: item?.model ?? null });
      }}>
        <option value="">${!found ? "Buscando…" : found.length ? "Elige un modelo" : "Sin modelos disponibles"}</option>
        ${options.map((item) => html`<option value=${id(item)}>${item.model} · ${item.url}</option>`)}
      </select>
    </label>
    <button type="button" class="link" onClick=${() => refresh(attempt + 1)}>Volver a buscar</button>`;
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
    ? "Buscando…"
    : url && !models.length
      ? "En esa dirección no contesta nadie."
      : models.length || local
        ? "Lo dice sin gastar uso de ninguna cuenta. Si no contesta, lo dice quien reparte."
        : "También puede decirlo una IA de tu ordenador, sin gastar uso: abre Ollama o LM Studio con algún modelo.";
  return html`
    <div class="local">
      <label class="inline">
        Si merece la pena repartir, lo dice
        <select value=${local ? id(local) : ""} onChange=${pick}>
          <option value="">Quien reparte</option>
          ${all.map((one) => html`<option value=${id(one)}>${one.model}, en ${one.url.includes("127.0.0.1") ? "este ordenador" : one.url.split("://").pop()}</option>`)}
        </select>
        ${url === null && html`<button type="button" class="link" onClick=${() => setUrl("")}>Está en otro ordenador</button>`}
      </label>
      ${url !== null && html`<label class="inline">
        Su dirección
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
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return html`<${Dialog} title=${"Copias de " + project.name} onClose=${onClose} locked=${busy}>
    <p>Estos extras llegarán a las copias nuevas. Las que ya existen conservan sus ajustes.</p>
    <div class="buttons">
      <button onClick=${() => setProfile({ copy: [], link: [] })}>Sin extras</button>
      <button onClick=${() => setProfile(settings)}>Usar ajustes generales</button>
    </div>
    <label>Archivos que se copian
      <textarea rows="3" spellcheck="false" value=${profile.copy.join("\n")} placeholder="Ninguno"
        onInput=${(e) => setProfile({ ...profile, copy: e.target.value.split("\n") })} />
    </label>
    <label>Carpetas que se comparten
      <textarea rows="3" spellcheck="false" value=${profile.link.join("\n")} placeholder="Ninguna"
        onInput=${(e) => setProfile({ ...profile, link: e.target.value.split("\n") })} />
    </label>
    <p>Usa una ruta por línea. Compartir una carpeta permite modificar el original. «Sin extras» mantiene los archivos versionados y no limita lo que cada programa puede leer fuera de su copia.</p>
    ${error && html`<p class="removed" role="alert">${error}</p>`}
    <div class="buttons end">
      <button disabled=${busy} onClick=${onClose}>Cancelar</button>
      <button disabled=${busy} class="primary" onClick=${save}>${sending ? "Guardar y enviar" : "Guardar para este proyecto"}</button>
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
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return html`<${Dialog} title=${"Pasárselo a " + NAME[to]} onClose=${onClose} locked=${busy}>
    <p>${NAME[from]} dejó estos cambios. Puedes juntarlos con la copia de ${NAME[to]} o pasarle solo el encargo. La copia de ${NAME[from]} se conserva.</p>
    <ul class="handoff-files">${changes.map((file) => html`<li><code>${file.path}</code> <${Count} ...${file} /></li>`)}</ul>
    ${error && html`<p class="removed" role="alert">${error}</p>`}
    <div class="buttons end">
      <button disabled=${busy} onClick=${() => start(false)}>Solo el encargo</button>
      <button class="primary" disabled=${busy} onClick=${() => start(true)}>Continuar con los archivos</button>
    </div>
  <//>`;
}
