import { html, useEffect, useLayoutEffect, useMemo, useRef, useState } from "./vendor/preact.js";
import { Icon } from "./icons.js";
import {
  FAILURE,
  NAME,
  SETUP,
  TERMINAL,
  beingReviewed,
  clock,
  doing,
  loginCommand,
  other,
  plural,
  statusText,
  summary,
} from "./text.js";

/** El carril de una IA: su conversación, lo que hace ahora y los cambios que tiene listos. */
export function Lane({ agent, info, entries, tool, strengths, proposal, conflicts, act }) {
  const lane = info?.[agent];
  const working = lane?.status === "working";
  const flow = usePinnedToBottom();
  const blocks = useMemo(() => toBlocks(entries, agent), [entries, agent]);
  const lastFailure = blocks.findLast((block) => block.type === "failure");
  const lastReview = blocks.findLast((block) => block.type === "review");

  const view = (block, index) => {
    const live = working && index === blocks.length - 1;
    switch (block.type) {
      case "actions":
        return html`<${Actions} items=${block.items} live=${live} />`;
      case "message":
        return html`<div class="prose" dangerouslySetInnerHTML=${{ __html: block.html }} />`;
      case "request":
        return html`<div class="request">
          <p class="who">${block.lane ? "Tú" : "Tú, a las dos"}</p>
          <p class="text">${block.text}</p>
        </div>`;
      case "tasks":
        return html`<${Tasks} tasks=${block.tasks} />`;
      case "review":
        return html`<${Review} ...${{ block, info, agent, act }} current=${block === lastReview} />`;
      case "applied":
        return html`<${Applied} ...${{ block, agent, act }} />`;
      case "failure":
        return html`<${Failure} ...${{ block, agent, tool, act }}
          current=${lane?.status === "failed" && block === lastFailure} />`;
      default:
        return html`<p class="notice">${block.text}</p>`;
    }
  };

  return html`
    <section class="lane ${agent} ${lane?.status ?? "idle"}" aria-labelledby="lane-${agent}">
      <header>
        <h2 id="lane-${agent}">${NAME[agent]}</h2>
        <p class="state" aria-live="polite">${info ? statusText(info, agent) : toolText(tool)}</p>
        ${working && html`<${Clock} since=${lane.since} />`}
        ${working && html`<button class="quiet" onClick=${() => act.stop(agent)}>${Icon.stop}Parar</button>`}
      </header>
      <div class="flow" ref=${flow} tabindex="-1">
        ${blocks.map((block, index) => html`<div class="block" key=${block.id}>${view(block, index)}</div>`)}
        ${!info && tool?.state === "ready" && html`<${Strengths} text=${strengths} act=${act} />`}
        ${!info && tool && tool.state !== "ready" && html`<${Setup} agent=${agent} tool=${tool} act=${act} />`}
        ${proposal && html`<${Proposal} ...${{ agent, proposal, act }} />`}
      </div>
      ${lane?.changes.length > 0 && html`<${Changes} ...${{ agent, info, conflicts, act }} />`}
    </section>
  `;
}

/** Las acciones seguidas se juntan en un solo bloque: lo que importa es lo que dice. */
function toBlocks(entries, agent) {
  const blocks = [];
  for (const entry of entries) {
    if (entry.lane && entry.lane !== agent) continue;
    const last = blocks.at(-1);
    if (entry.type !== "action") blocks.push(entry);
    else if (last?.type === "actions") last.items.push(entry);
    else blocks.push({ id: entry.id, type: "actions", items: [entry] });
  }
  return blocks;
}

/** Sigue lo último mientras el usuario no suba a leer algo. */
function usePinnedToBottom() {
  const ref = useRef();
  const pinned = useRef(true);
  useEffect(() => {
    const el = ref.current;
    const onScroll = () => (pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60);
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, []);
  useLayoutEffect(() => {
    if (pinned.current) ref.current.scrollTop = ref.current.scrollHeight;
  });
  return ref;
}

function Clock({ since }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return html`<span class="clock">${clock(now - since)}</span>`;
}

function Actions({ items, live }) {
  const last = items.at(-1);
  const failed = items.filter((item) => item.state === "failed").length;
  const blocked = items.filter((item) => item.state === "blocked").length;
  return html`
    <details class="actions">
      <summary>
        ${Icon.chevron}
        <span class="what">${live && last.state === "running" ? doing(last) : summary(items)}</span>
        ${failed > 0 && html`<span class="tag">${failed} con error</span>`}
        ${blocked > 0 && html`<span class="tag bad">${blocked} sin permiso</span>`}
      </summary>
      <ol>
        ${items.map((item) => html`<li key=${item.id}><${Action} ...${item} /></li>`)}
      </ol>
    </details>
  `;
}

const VERB = { read: "Leer", edit: "Editar", command: "Ejecutar", search: "Buscar", web: "Web", other: "Usar" };
const RESULT = { running: "…", failed: "error", blocked: "sin permiso" };

function Action({ kind, label, state, output }) {
  const line = html`
    <span class="verb">${VERB[kind]}</span>
    <code>${label}</code>
    ${RESULT[state] && html`<span class="tag ${state === "blocked" ? "bad" : ""}">${RESULT[state]}</span>`}
  `;
  if (!output) return html`<div class="line">${line}</div>`;
  return html`<details><summary class="line">${line}</summary><pre>${output}</pre></details>`;
}

const Tasks = ({ tasks }) => html`
  <div class="card">
    <h3>${tasks.length === 1 ? "Su tarea" : "Sus tareas"}</h3>
    <ol class="tasks">
      ${tasks.map(
        (task) => html`<li><details><summary>${task.title}</summary><p class="text">${task.instructions}</p></details></li>`,
      )}
    </ol>
  </div>
`;

function Review({ block, info, agent, act, current }) {
  const author = other(agent);
  const busy = info[author].status === "working";
  return html`
    <div class="card">
      <h3>Lo que ve en el trabajo de ${NAME[author]}</h3>
      <div class="prose" dangerouslySetInnerHTML=${{ __html: block.html }} />
      ${current && html`<button disabled=${busy} onClick=${() => act.fix(agent)}>Que lo corrija ${NAME[author]}</button>`}
    </div>
  `;
}

const Applied = ({ block, agent, act }) => html`
  <p class="applied ${block.undone ? "undone" : ""}">
    <span>${block.undone ? "Deshecho en tu proyecto: " : "En tu proyecto: "}${plural(block.files, "archivo", "archivos")}</span>
    <button class="link" onClick=${() => act.showDiff(agent, block.id)}>Ver</button>
    ${!block.undone && html`<button class="link" onClick=${() => act.undo(block.id)}>Deshacer</button>`}
  </p>
`;

function Failure({ block, agent, tool, act, current }) {
  const setup = SETUP[agent];
  const peer = NAME[other(agent)];
  const stopped = block.kind === "stopped";
  const known = block.kind !== "other" && !stopped;
  const title = stopped ? block.message : FAILURE[block.kind](agent);
  return html`
    <div class="card failure ${block.kind}">
      <h3>${title}</h3>
      ${!stopped && html`<p class="text">${block.message}</p>`}
      ${current && block.kind === "logged_out" && html`<${Login} agent=${agent} tool=${tool} />`}
      ${current && block.kind === "not_installed" && html`<${Command} text=${setup.install} before=${`Instálalo desde ${TERMINAL}:`} />`}
      ${current && html`<div class="buttons">
        <button onClick=${() => act.retry(agent, false)}>Reintentar</button>
        ${known && html`<button onClick=${() => act.retry(agent, true)}>Pasárselo a ${peer}</button>`}
      </div>`}
    </div>
  `;
}

const toolText = (tool) =>
  ({
    ready: tool?.api_key ? "Listo, con clave de API" : "Listo",
    logged_out: "Sin sesión iniciada",
    missing: "Sin instalar",
  })[tool?.state] ?? "Comprobando";

const Strengths = ({ text, act }) => html`
  <div class="strengths">
    <h3>Se le da mejor</h3>
    <p>${text || "Aún no lo has dicho. Sirve para repartir el trabajo."}</p>
    <button class="link" onClick=${act.openSettings}>Cambiar</button>
  </div>
`;

function Setup({ agent, tool, act }) {
  const setup = SETUP[agent];
  return html`
    <div class="setup">
      ${tool.state === "missing"
        ? html`
            <h3>Falta instalar ${setup.program}</h3>
            <p>Es el programa oficial con el que Unified maneja a ${NAME[agent]}.</p>
            <${Command} text=${setup.install} before=${`Instálalo desde ${TERMINAL}:`} />
            <p>Cuando acabe, vuelve aquí para iniciar sesión con ${setup.account}.</p>
          `
        : html`<h3>Falta iniciar sesión</h3><${Login} agent=${agent} tool=${tool} />`}
      <div class="buttons">
        <button onClick=${act.detectTools}>Comprobar otra vez</button>
        <a href=${setup.docs}>Instrucciones oficiales</a>
      </div>
    </div>
  `;
}

const Login = ({ agent, tool }) =>
  tool?.program &&
  html`<${Command} text=${loginCommand(agent, tool.program)} before=${`Entra desde ${TERMINAL} con ${SETUP[agent].account}:`} />`;

function Command({ before, text }) {
  const code = useRef();
  const copy = () => {
    getSelection().selectAllChildren(code.current);
    document.execCommand("copy");
  };
  return html`<p class="command">${before}<span><code ref=${code}>${text}</code><button class="link" onClick=${copy}>Copiar</button></span></p>`;
}

/** Las tareas que le tocarían, antes de que el usuario dé el visto bueno. */
function Proposal({ agent, proposal, act }) {
  const mine = proposal.map((task, index) => ({ ...task, index })).filter((task) => task.agent === agent);
  const [to, arrow] = [NAME[other(agent)], agent === "claude" ? Icon.right : Icon.left];
  return html`
    <div class="proposal">
      <h3>${mine.length ? "Le tocaría" : "En este reparto no tiene tareas"}</h3>
      ${mine.map(
        (task) => html`
          <div class="card" key=${task.index}>
            <details>
              <summary>${task.title}</summary>
              <textarea aria-label="Instrucciones" rows="6" value=${task.instructions}
                onInput=${(e) => act.editTask(task.index, { instructions: e.target.value })} />
            </details>
            <div class="buttons">
              <button class="quiet" onClick=${() => act.editTask(task.index, { agent: other(agent) })}>
                ${agent === "gpt" && arrow}Pasar a ${to}${agent === "claude" && arrow}
              </button>
              <button class="quiet" onClick=${() => act.editTask(task.index, null)}>Quitar</button>
            </div>
          </div>
        `,
      )}
    </div>
  `;
}

function Changes({ agent, info, conflicts, act }) {
  const { changes, status } = info[agent];
  const peer = other(agent);
  const locked = status === "working" || beingReviewed(info, agent);
  const total = (key) => changes.reduce((sum, file) => sum + file[key], 0);
  return html`
    <footer>
      ${conflicts && html`<div class="clash" role="alert">
        <p>No se ha pasado nada: choca con lo que ya hay en tu proyecto en ${conflicts.map((file, i) => html`${i > 0 && ", "}<code>${file}</code>`)}.</p>
        <div class="buttons">
          <button class="primary" onClick=${() => act.resolve(agent)}>Que lo resuelva ${NAME[agent]}</button>
          <button onClick=${() => act.discard(agent)}>Descartar lo de ${NAME[agent]}</button>
        </div>
      </div>`}
      <div class="changes">
        <button class="link" onClick=${() => act.showDiff(agent)}>
          ${plural(changes.length, "archivo", "archivos")}
          <span class="added">+${total("added")}</span>
          <span class="removed">−${total("removed")}</span>
        </button>
        ${!locked && !conflicts && html`<div class="buttons">
          <button disabled=${info[peer].status === "working"} onClick=${() => act.review(agent)}>Que lo revise ${NAME[peer]}</button>
          <button class="primary" onClick=${() => act.apply(agent)}>Pasar a mi proyecto</button>
        </div>`}
      </div>
    </footer>
  `;
}
