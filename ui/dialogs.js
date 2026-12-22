import { html, useEffect, useLayoutEffect, useRef, useState } from "./vendor/preact.js";
import { Icon } from "./icons.js";
import { AGENTS, NAME, SETUP, plural } from "./text.js";

function Dialog({ title, onClose, wide, actions, children }) {
  const ref = useRef();
  useLayoutEffect(() => ref.current.showModal(), []);
  const onBackdrop = (event) => event.target === ref.current && ref.current.close();
  return html`
    <dialog ref=${ref} class=${wide ? "wide" : ""} aria-label=${title} onClose=${onClose} onMouseDown=${onBackdrop}>
      <div class="sheet">
        <header>
          <h2>${title}</h2>
          ${actions}
          <button class="quiet" aria-label="Cerrar" onClick=${() => ref.current.close()}>${Icon.close}</button>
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

function File({ path, old_path, status, added, removed, binary, lines, truncated }) {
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

export function Settings({ settings, tools, onSave, onClose }) {
  const [draft, setDraft] = useState(settings);
  const [lists, setLists] = useState({ copy: settings.copy.join("\n"), link: settings.link.join("\n") });
  const set = (patch) => setDraft((old) => ({ ...old, ...patch }));
  const setAgent = (agent, patch) => setDraft((old) => ({ ...old, [agent]: { ...old[agent], ...patch } }));
  const submit = async (event) => {
    event.preventDefault();
    if (await onSave({ ...draft, copy: toLines(lists.copy), link: toLines(lists.link) })) onClose();
  };
  const agentFields = (agent) => html`
    <fieldset class=${agent}>
      <legend>${NAME[agent]}</legend>
      <label>
        Se le da mejor
        <textarea rows="4" value=${draft[agent].strengths} onInput=${(e) => setAgent(agent, { strengths: e.target.value })} />
      </label>
      <label>
        Modelo
        <input value=${draft[agent].model ?? ""} placeholder="El que tengas puesto en ${SETUP[agent].program}" spellcheck="false"
          onInput=${(e) => setAgent(agent, { model: e.target.value.trim() || null })} />
      </label>
      <label>
        Ruta del programa
        <input value=${draft[agent].program ?? ""} placeholder=${tools?.[agent].program ?? "Se busca sola"} spellcheck="false"
          onInput=${(e) => setAgent(agent, { program: e.target.value.trim() || null })} />
      </label>
    </fieldset>
  `;
  return html`
    <${Dialog} title="Ajustes" onClose=${onClose}>
      <form onSubmit=${submit}>
        <div class="pair">${AGENTS.map(agentFields)}</div>
        <fieldset>
          <legend>Reparto</legend>
          <label class="inline">
            Lo propone
            <select value=${draft.planner} onChange=${(e) => set({ planner: e.target.value })}>
              ${AGENTS.map((agent) => html`<option value=${agent}>${NAME[agent]}</option>`)}
            </select>
          </label>
          <label class="inline">
            <input type="checkbox" checked=${draft.confirm_plan} onChange=${(e) => set({ confirm_plan: e.target.checked })} />
            Enseñármelo antes de empezar
          </label>
        </fieldset>
        <fieldset>
          <legend>Lo que git ignora</legend>
          <p>Cada IA trabaja en una copia de tu proyecto, y lo que git ignora no se copia. Esto sí llega, uno por línea:</p>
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
        <div class="buttons end">
          <button type="button" onClick=${onClose}>Cancelar</button>
          <button class="primary">Guardar</button>
        </div>
      </form>
    <//>
  `;
}
