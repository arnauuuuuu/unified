import { html, useEffect, useLayoutEffect, useMemo, useRef, useState } from "./vendor/preact.js";
import { Icon } from "./icons.js";
import { Model } from "./model.js";
import {
  AGENTS,
  FAILURE,
  NAME,
  OPEN_TERMINAL,
  SETUP,
  TERMINAL,
  UNBLOCK,
  clock,
  doing,
  isLocked,
  isWorking,
  loginCommand,
  names,
  plural,
  statusText,
  summary,
} from "./text.js";

/** El carril de una IA: su conversación, lo que hace ahora y los cambios que tiene listos. */
export function Lane({ agent, team, info, entries, tool, models, settings, profile, proposal, conflicts, zoomed, onZoom, act }) {
  const lane = info?.[agent];
  const previous = lane?.workspace?.profile;
  const oldProfile = lane?.workspace && profile && (!previous || ["copy", "link"].some((key) =>
    JSON.stringify(profile[key]) !== JSON.stringify(previous[key])));
  const working = lane?.status === "working";
  // Si ha fallado por eso, lo que hay que hacer ya sale con el fallo.
  const lacking = !working && (["missing", "logged_out"].includes(tool?.state) || tool?.sandbox_blocked);
  const explained = lane?.status === "failed" && ["not_installed", "logged_out"].includes(lane.failure?.kind);
  const others = team.filter((other) => other !== agent);
  const flow = usePinnedToBottom(Boolean(info));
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
          <p class="who">${block.to.length > 2 ? `Tú, a ${names(block.to)}` : block.to.length > 1 ? "Tú, a las dos" : "Tú"}</p>
          <p class="text">${block.text}</p>
        </div>`;
      case "tasks":
        return html`<${Tasks} tasks=${block.tasks} />`;
      case "review":
        return html`<${Review} ...${{ block, info, act }} current=${block === lastReview} />`;
      case "applied":
        return html`<${Applied} ...${{ block, agent, act }} />`;
      case "failure":
        return html`<${Failure} ...${{ block, agent, others, info, tool, act }}
          current=${lane?.status === "failed" && block === lastFailure} />`;
      default:
        return html`<p class="notice">${block.text}</p>`;
    }
  };

  return html`
    <section class="lane ${agent} ${lane?.status ?? "idle"}" aria-labelledby="lane-${agent}">
      <header>
        <h2 id="lane-${agent}">${NAME[agent]}</h2>
        ${agent.startsWith("local") ? html`<button class="link" onClick=${act.openSettings}>${(working ? lane : settings).model || "Elegir modelo"}</button>` : models && !lacking && html`<${Model} ...${{ agent, models }} chosen=${working ? lane : settings} disabled=${working} onChange=${(change) => act.tune(agent, change)} />`}
        <p class="state" aria-live="polite">${info && !(lacking && lane.status === "idle") ? statusText(info, agent) : toolText(tool)}</p>
        ${working && html`<${Clock} since=${lane.since} />`}
        ${working && html`<button class="quiet" onClick=${() => act.stop(agent)}>${Icon.stop}Parar</button>`}
        ${onZoom && html`<button class="quiet zoom" onClick=${onZoom} aria-label=${zoomed ? "Ver todas" : `Ampliar a ${NAME[agent]}`}
          title=${zoomed ? "Ver todas" : "Ampliar"}>${zoomed ? Icon.shrink : Icon.expand}</button>`}
      </header>
      <div class="flow" ref=${flow} tabindex="-1">
        ${oldProfile && html`<p class="notice">Esta copia conserva los ajustes anteriores.</p>`}
        ${blocks.map((block, index) => html`<div class="block" key=${block.id}>${view(block, index)}</div>`)}
        ${!info && tool?.state === "ready" && !lacking && html`<${Strengths} text=${settings.strengths} act=${act} />`}
        ${proposal && html`<${Proposal} ...${{ agent, team: info.plan.team, proposal, act }} />`}
        ${lacking && !explained && html`<${Setup} agent=${agent} tool=${tool} act=${act} />`}
      </div>
      ${lane?.changes.length > 0 && html`<${Changes} ...${{ agent, others, info, conflicts, act }} />`}
    </section>
  `;
}

/** Las acciones seguidas se juntan en un solo bloque: lo que importa es lo que dice. */
function toBlocks(entries, agent) {
  const blocks = [];
  for (const entry of entries) {
    if (entry.lane ? entry.lane !== agent : entry.to && !entry.to.includes(agent)) continue;
    const last = blocks.at(-1);
    if (entry.type !== "action") blocks.push(entry);
    else if (last?.type === "actions") last.items.push(entry);
    else blocks.push({ id: entry.id, type: "actions", items: [entry] });
  }
  return blocks;
}

/** Sigue lo último mientras el usuario no suba a leer algo. */
function usePinnedToBottom(enabled) {
  const ref = useRef();
  const pinned = useRef(true);
  useEffect(() => {
    const el = ref.current;
    const onScroll = () => (pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60);
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, []);
  useLayoutEffect(() => {
    if (enabled && pinned.current) ref.current.scrollTop = ref.current.scrollHeight;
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

/** Un botón si solo hay a quién; si hay varias, una lista para elegir. */
function Give({ label, among, isBusy = () => false, onGive }) {
  if (among.length < 2) {
    return among.map((agent) => html`<button disabled=${isBusy(agent)} onClick=${() => onGive(agent)}>${label} ${NAME[agent]}</button>`);
  }
  const onChange = (event) => {
    const agent = event.target.value;
    event.target.value = "";
    onGive(agent);
  };
  return html`
    <select class="give" aria-label=${label} value="" disabled=${among.every(isBusy)} onChange=${onChange}>
      <option value="" hidden>${label}…</option>
      ${among.map((agent) => html`<option value=${agent} disabled=${isBusy(agent)}>${NAME[agent]}</option>`)}
    </select>
  `;
}

function Review({ block, info, act, current }) {
  const { author } = block;
  const stale = block.reviewed !== info[author].workspace?.head || !block.reviewed;
  const locked = isLocked(info, author) || !!info.pipeline;
  return html`
    <div class="card">
      <h3>Lo que ve en el trabajo de ${NAME[author]}</h3>
      <div class="prose" dangerouslySetInnerHTML=${{ __html: block.html }} />
      ${current && info[author].changes.length > 0 && html`
        ${stale && html`<p class="notice">${block.reviewed ? "La copia cambió desde esta revisión." : "Esta revisión antigua no guarda la versión."}</p>`}
        <div class="buttons">
          ${block.reviewed && html`<button disabled=${locked} onClick=${() => act.since(block.id)}>Ver qué cambió</button>`}
          ${stale
            ? html`<button disabled=${locked || isLocked(info, block.lane)} onClick=${() => act.review(author, block.lane)}>Revisar de nuevo</button>`
            : html`<button disabled=${locked} onClick=${() => act.fix(block.id)}>Que lo corrija ${NAME[author]}</button>`}
        </div>`}

    </div>
  `;
}

const Applied = ({ block, agent, act }) => html`
  <p class="applied ${block.undone ? "undone" : ""}">
    <span>${block.participants?.length > 1 && names(block.participants) + " · "}${block.undone ? "Deshecho en tu proyecto: " : "En tu proyecto: "}${plural(block.files, "archivo", "archivos")}</span>
    <button class="link" onClick=${() => act.showDiff(agent, block.id, block.participants)}>Ver</button>
    ${!block.undone && html`<button class="link" onClick=${() => act.undo(block.id)}>Deshacer</button>`}
  </p>
`;

function Failure({ block, agent, others, info, tool, act, current }) {
  const { order } = info[agent];
  // Las revisiones y correcciones se reintentan con la misma IA.
  const able = info.pipeline || ["review", "fix", "resolve"].includes(order?.type) || order?.mine?.[0]?.stage === 7 ? [] : others;
  const stopped = block.kind === "stopped";
  const known = block.kind !== "other" && !stopped;
  const title = stopped ? block.message : FAILURE[block.kind](agent);
  return html`
    <div class="card failure ${block.kind}">
      <h3>${title}</h3>
      ${!stopped && html`<p class="text">${block.message}</p>`}
      ${current && ["not_installed", "logged_out"].includes(block.kind) && html`<${Steps} agent=${agent} tool=${tool} failed />`}
      ${current && html`<div class="buttons">
        <button onClick=${() => act.retry(agent)}>Reintentar</button>
        ${known && html`<${Give} label="Pasárselo a" among=${able} isBusy=${(other) => isLocked(info, other)} onGive=${(other) => act.retry(agent, other)} />`}
      </div>`}
    </div>
  `;
}

const toolText = (tool) =>
  ({
    ready: tool?.sandbox_blocked ? "Le falta un permiso" : tool?.api_key ? "Listo, con clave de API" : "Listo",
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

/** Lo que falta para que pueda trabajar: su programa, la sesión y, en algún Linux, un permiso. */
function Setup({ agent, tool, act }) {
  const { program, account, docs } = SETUP[agent];
  const blocked = tool.state === "ready";
  const { title, text } = {
    missing: {
      title: `Falta instalar ${program}`,
      text: `Es el programa oficial con el que Unified maneja a ${NAME[agent]}. Solo hay que instalarlo una vez.`,
    },
    logged_out: { title: "Falta iniciar sesión", text: `${program} ya está. Ahora entra con ${account}.` },
    ready: {
      title: "Falta un permiso",
      text: `${NAME[agent]} trabaja en una zona protegida y tu Linux no le deja crearla, así que no podría hacer nada. Es lo normal en Ubuntu 24.04 y se arregla una sola vez.`,
    },
  }[tool.state];
  return html`
    <div class="setup">
      <h3>${title}</h3>
      <p>${text}</p>
      <${Steps} ...${{ agent, tool, blocked }} />
      <div class="buttons">
        <button onClick=${act.detectTools}>Comprobar otra vez</button>
        <a href=${blocked ? UNBLOCK.docs : docs}>Instrucciones oficiales</a>
      </div>
    </div>
  `;
}

function Steps({ agent, tool, blocked, failed }) {
  const { install, enter } = SETUP[agent];
  const paste = `Copia esto, pégalo en ${TERMINAL} y pulsa Intro:`;
  return html`
    <ol class="steps">
      <li>${OPEN_TERMINAL}</li>
      ${blocked
        ? html`
            <li>${paste}<${Command} text=${UNBLOCK.command} /></li>
            <li>Te pide la contraseña del ordenador. Escríbela, aunque no se vea, y pulsa Intro.</li>
            <li>Cuando acabe, vuelve aquí: Unified lo ve solo.</li>
          `
        : tool?.program
          ? html`
              <li>${paste}<${Command} text=${loginCommand(agent, tool.program)} /></li>
              <li>${enter}</li>
              <li>${failed ? "Vuelve aquí y pulsa «Reintentar»." : "Vuelve aquí: Unified ve solo que ya has entrado."}</li>
            `
          : html`
              <li>${paste}<${Command} text=${install} /></li>
              <li>Cuando acabe, vuelve aquí: Unified lo ve solo y te dice cómo entrar con tu cuenta. Si al final sale un aviso sobre el «PATH», no tienes que hacer nada.</li>
            `}
    </ol>
  `;
}

function Command({ text }) {
  const code = useRef();
  const [copied, setCopied] = useState(false);
  const copy = () => {
    getSelection().selectAllChildren(code.current);
    setCopied(document.execCommand("copy"));
  };
  return html`<span class="command"><code ref=${code}>${text}</code><button class="link" onClick=${copy}>${copied ? "Copiado" : "Copiar"}</button></span>`;
}

/** Las tareas que le tocarían, antes de que el usuario dé el visto bueno. */
function Proposal({ agent, team, proposal, act }) {
  const mine = proposal.map((task, index) => ({ ...task, index })).filter((task) => task.agent === agent);
  const others = team.filter((other) => other !== agent);
  const toRight = AGENTS.indexOf(agent) < AGENTS.indexOf(others[0]);
  const give = (task, agent) => act.editTask(task.index, { agent });
  return html`
    <div class="proposal">
      <h3>${mine.length ? "Le tocaría" : "En este reparto no tiene tareas"}</h3>
      ${mine.map(
        (task) => html`
          <div class="card" key=${task.index}>
            <details>
              <summary>${task.title}</summary>
              <textarea aria-label="Instrucciones" rows="6" value=${task.instructions} placeholder="Tu mensaje, tal cual. Si quieres, añade algo."
                onInput=${(e) => act.editTask(task.index, { instructions: e.target.value })} />
            </details>
            <div class="buttons">
              <select class="give" aria-label="Etapa de ${NAME[agent]}" value=${task.stage ?? 1}
                onChange=${(e) => act.editTask(task.index, { stage: Number(e.target.value) })}>
                ${[1, 2, 3, 4, 5, 6].map((n) => html`<option value=${n}>Etapa ${n}</option>`)}
                <option value="7">Revisión final</option>
              </select>
              ${others.length === 1
                ? html`<button class="quiet" onClick=${() => give(task, others[0])}>
                    ${!toRight && Icon.left}Pasar a ${NAME[others[0]]}${toRight && Icon.right}
                  </button>`
                : html`<${Give} label="Pasar a" among=${others} onGive=${(other) => give(task, other)} />`}
              <button class="quiet" onClick=${() => act.editTask(task.index, null)}>Quitar</button>
            </div>
          </div>
        `,
      )}
    </div>
  `;
}

function Changes({ agent, others, info, conflicts, act }) {
  const { changes } = info[agent];
  const locked = isLocked(info, agent) || !!info.pipeline;
  const total = (key) => changes.reduce((sum, file) => sum + file[key], 0);
  return html`
    <footer>
      ${info[agent].inputs?.length > 0 && html`<p class="inherited">
        ${info[agent].inputs.some(([a, head]) => info[a].workspace?.head !== head)
          ? "Ha cambiado una etapa anterior. Revisa esta copia antes de entregarla."
          : "Incluye lo de " + names(info[agent].inputs.map(([a]) => a)) + "."}
      </p>`}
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
          <${Give} label="Que lo revise" among=${others} isBusy=${(other) => isWorking(info, other)} onGive=${(other) => act.review(agent, other)} />
          <button class="primary" onClick=${() => act.apply(agent)}>Pasar a mi proyecto</button>
        </div>`}
      </div>
    </footer>
  `;
}
