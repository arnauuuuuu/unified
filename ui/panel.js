import { html, useEffect, useMemo, useState } from "./vendor/preact.js";
import { NAME, clock, statusText } from "./text.js";
import { describe, historyOf, segments, snapshot } from "./activity.js";
import { Icon } from "./icons.js";

export const views = { panel: "Panel", flow: "Flujo", time: "Tiempo", chats: "Chats" };

export function preferences() {
  const view = localStorage.getItem("vista");
  const theme = localStorage.getItem("tema");
  return {
    view: Object.hasOwn(views, view) ? view : "panel",
    theme: ["light", "dark"].includes(theme) ? theme : "auto",
    motion: localStorage.getItem("animar") !== "no",
  };
}

export function Appearance({ value, change }) {
  const field = (key) => (e) => change({ ...value, [key]: e.target.value });
  return html`<fieldset>
    <legend>Apariencia</legend>
    <div class="pair">
      <label>Vista de trabajo
        <select value=${value.view} onChange=${field("view")}>
          ${Object.entries(views).map(([v, name]) => html`<option value=${v}>${name}</option>`)}
        </select>
      </label>
      <label>Tema
        <select value=${value.theme} onChange=${field("theme")}>
          <option value="auto">Sistema</option><option value="light">Claro</option><option value="dark">Oscuro</option>
        </select>
      </label>
    </div>
    <label class="inline"><input type="checkbox" checked=${value.motion}
      onChange=${(e) => change({ ...value, motion: e.target.checked })} /> Animar las conexiones de las IA activas</label>
  </fieldset>`;
}

const logo = html`<svg class="logo" viewBox="0 0 32 32" aria-hidden="true">
  <rect width="32" height="32" rx="9" fill="#192743"/>
  <g fill="none" stroke-width="4" stroke-linecap="round">
    <path d="M9 8v8q0 7 7 7" stroke="#ff9567"/><path d="M23 8v8q0 7-7 7" stroke="#61ddc6"/>
  </g>
  <circle cx="16" cy="23" r="4" fill="white" stroke="#192743"/>
</svg>`;

const paths = {
  panel: "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  flow: "M3 3h6v6H3zM15 15h6v6h-6zM9 6h6q3 0 3 3v6M6 9v9h5",
  time: "M3 5h10M7 12h14M3 19h12M16 3v4M3 10v4M18 17v4",
  chats: "M3 4h18v13H9l-6 4ZM7 9h10M7 13h6",
  folder: "M3 19V5h7l2 3h9v11Z",
  moon: "M20 15a9 9 0 0 1-11-11 9 9 0 1 0 11 11Z",
  sun: "M12 7a5 5 0 1 0 .1 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",
  team: "M11 12a4 4 0 1 0-.1 0M3 20v-1q0-4 8-4t8 4v1M17 5a4 4 0 0 1 0 7M20 15q3 1 3 4",
  read: "M5 3h9l5 5v13H5ZM14 3v6h5M9 13h6m-6 4h4",
  command: "M4 5l7 7-7 7m9-1h7",
  edit: "M4 20l5-1 12-12-4-4L5 15zM14 6l4 4",
  play: "M6 4l13 8-13 8z",
  pause: "M8 5v14M16 5v14",
};

const icon = (name) => html`<svg class="ic" aria-hidden="true" viewBox="0 0 24 24"><path d=${paths[name]} /></svg>`;

export function Rail({ project, open, select, toggleTheme, dark, release, hasChanges }) {
  const button = (label, glyph, click) =>
    html`<button aria-label=${label} title=${label} onClick=${click}>${glyph}</button>`;
  return html`<nav class="up rail" aria-label="Navegación">
    ${logo}
    ${button("Proyectos y encargos", icon("folder"), () => open("projects"))}
    ${project && button("Nuevo encargo", Icon.plus, () => select(null))}
    <div class="sep"></div>
    ${button("Equipo", icon("team"), () => open("team"))}
    ${hasChanges && button("Archivos con cambios", icon("read"), () => open("files"))}
    <div class="spacer"></div>
    ${release && button("Actualizar Unified", Icon.download, () => open({ release }))}
    ${button(dark ? "Modo claro" : "Modo oscuro", icon(dark ? "sun" : "moon"), toggleTheme)}
    ${button("Ajustes", Icon.sliders, () => open("settings"))}
  </nav>`;
}

export function Header({ project, info, view, switchView, zoom, open }) {
  const title = info?.title || (project ? "Nuevo encargo" : "Abre un proyecto");
  return html`<div class="up head">
    <div class="headline">
      <button class="crumb" onClick=${() => open("projects")}>${icon("folder")} ${project?.name ?? "Proyectos"} ${Icon.chevrons}</button>
      <h2 title=${title}>${title}</h2>
    </div>
    ${zoom && html`<button class="back" onClick=${() => switchView(view)}>${Icon.left} Volver</button>`}
    ${
      !info?.plan &&
      html`<div class="panel switch">
      ${Object.entries(views).map(
        ([id, name]) => html`<button aria-pressed=${!zoom && view === id}
        onClick=${() => switchView(id)}>${icon(id)} ${name}</button>`,
      )}
    </div>`
    }
  </div>`;
}

const marks = {
  local: html`<path fill="none" stroke="currentColor" stroke-width="2" d="M3 4h18v13H3zM12 17v4M7 21h10M6 8l3 3-3 3m6 0h5"/>`,
  claude: Array.from(
    { length: 12 },
    (_, k) => html`<path d="M12 2v7" stroke="currentColor" stroke-width="2.5" transform=${`rotate(${k * 30} 12 12)`}/>`,
  ),
  gpt: Array.from(
    { length: 6 },
    (_, k) =>
      html`<path d="M8 14V7a5 5 0 0 1 9-2" stroke="currentColor" fill="none" stroke-width="1.7" transform=${`rotate(${k * 60} 12 12)`}/>`,
  ),
  gemini: html`<path d="M12 0Q12 12 24 12Q12 12 12 24Q12 12 0 12Q12 12 12 0"/>`,
  grok: html`<path d="M2 19 23 2 9 20zM18 10a8 8 0 1 1-5-6" stroke="currentColor" stroke-width="2" fill="none"/>`,
  kimi: html`<path d="M6 3v18M18 3L8 12l10 9" stroke-width="3" stroke="currentColor" fill="none"/>`,
  mistral: html`<path d="M2 3h5v5h10V3h5v18h-5V13h-2v4H9v-4H7v8H2z"/>`,
};

function Stats({ active, total, counts, start, end, past }) {
  const stat = (key, name, value, color, chart) => html`<div class="stat" style=${{ "--c": color }}>
    <div><div class="row">${icon(key)}${name}</div><div class="v">${value}</div></div>${chart}
  </div>`;
  const bars = (times) => {
    const bins = Array(12).fill(0);
    for (const t of times) bins[Math.min(11, Math.floor((12 * (t - start)) / (end - start)))]++;
    const scale = 28 / Math.max(1, ...bins);
    return html`<svg class="chart" viewBox="0 0 72 32" fill="var(--c)" aria-hidden="true">
      ${bins.map((n, i) => html`<rect x=${i * 6} y=${30 - n * scale} width="4" height=${n * scale} rx="1"/>`)}
    </svg>`;
  };
  return html`<div class="stats number">
    ${stat(
      "team",
      past ? "IA con actividad" : "IA activas",
      `${active} / ${total}`,
      "#5279fa",
      html`
      <svg class="chart ring" viewBox="0 0 42 42" aria-hidden="true">
        <circle cx="21" cy="21" r="16" stroke="var(--line)" stroke-width="4" fill="none"/>
        <circle cx="21" cy="21" r="16" pathLength="100" stroke="var(--c)" stroke-width="4" fill="none"
          stroke-dasharray=${`${(100 * active) / total} 100`} transform="rotate(-90 21 21)"/>
      </svg>`,
    )}
    ${stat("read", "Lecturas", counts.read.length, "#9464dc", bars(counts.read))}
    ${stat("edit", "Ediciones", counts.edit.length, "#ed7852", bars(counts.edit))}
    ${stat("command", "Comandos", counts.command.length, "#119d96", bars(counts.command))}
  </div>`;
}

const actionState = { read: "Leyendo", edit: "Editando", command: "Ejecutando", search: "Buscando", web: "Consultando" };

function MapView({ rows, info, tools, project, last, past, animate, focus, models }) {
  const left = Math.ceil(rows.length / 2);
  const nodes = rows.map(({ agent }, i) => {
    const x = i < left ? 18 : 82;
    const y = 50 + ((i % left) - ((i < left ? left : rows.length - left) - 1) / 2) * Math.min(32, 100 / left);
    const lane = info?.[agent];
    const event = last[agent];
    const working = lane?.status === "working";
    const tool = tools?.[agent];
    const missing = tool && (tool.state !== "ready" || tool.sandbox_blocked);
    const running = working && event?.type === "action" && event.state === "running" && event.at >= lane.since;
    let state = "Disponible";
    if (past) state = event ? describe(event) : "Sin actividad";
    else if (running) state = actionState[event.kind] ?? "Trabajando";
    else if (lane && lane.status !== "idle") state = statusText(info, agent);
    else if (missing) state = "Configurar";
    else if (!tool) state = "Comprobando";
    else if (info) state = statusText(info, agent);
    const sub =
      (event?.type === "action" && event.label.split("\n")[0]) ||
      (!past && (lane?.changes[0]?.path || lane?.model || models[agent]?.own?.name)) ||
      state;
    return { agent, x, y, state, sub, moving: !past && working, attention: !past && (missing || lane?.status === "failed") };
  });
  return html`<div class=${`panel map ${animate ? "" : "stopped"}`} style=${left > 3 ? { minHeight: left * 86 + "px" } : {}}>
    <svg class="links" viewBox="0 0 1000 300" preserveAspectRatio="none" stroke-linecap="round" fill="none" aria-hidden="true">
      ${nodes.map(({ agent, x, y, moving, attention }, i) => {
        const d = `M${x * 10} ${y * 3} C${x < 50 ? 490 : 510} ${y * 3} ${x < 50 ? 345 : 655} 150 500 150`;
        return html`<g class=${agent} stroke="var(--own)">
          <path d=${d} stroke-width="2" opacity=".65" stroke-dasharray=${attention ? "5 5" : null}/>
          ${
            moving &&
            html`<path d=${d} class="bead" pathLength="100" stroke-width="4" stroke-dasharray="4 46"
            style=${{ animationDelay: `${-i * 0.57}s` }}/>`
          }
        </g>`;
      })}
    </svg>
    <div class="hub"><div class="heart">${logo}</div><b title=${project?.path}>${project?.name ?? "Unified"}</b></div>
    ${nodes.map(
      ({ agent, x, y, state, sub, attention }) => html`<button class=${`person node ${agent}`}
      title=${`${NAME[agent]} · ${state} · ${sub} — Abrir conversación actual`}
      style=${{ left: x + "%", top: y + "%" }} onClick=${() => focus(agent)}>
      <span class="badge"><svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">${marks[agent] ?? marks.local}</svg></span>
      <span class="identity"><span class="agentname">${NAME[agent]}</span>
        ${sub !== state && html`<span class="what">${sub}</span>`}</span>
      <span class=${attention ? "state ask" : "state"}>${state}</span>
    </button>`,
    )}
  </div>`;
}

function Timeline({ rows, start, end, position, seek, playing, toggle, focus, live }) {
  const duration = end - start;
  const tracks = useMemo(() => rows.map(({ own }) => segments(own, start, end)), [rows, start, end]);
  const playLabel = playing ? "Pausar reproducción" : "Reproducir actividad";
  return html`<div class="panel timeline">
    <div class="row clocktop">
      <h3 title="Cada tramo muestra el último evento registrado hasta el siguiente.">Actividad</h3>
      <span class="number muted sm">${clock(position - start)} / ${clock(duration)}</span>
      <button class="end live" disabled=${live} onClick=${() => seek(null)}>${live ? "Último estado" : "Volver al presente"}</button>
      <button title=${playLabel} aria-label=${playLabel} onClick=${toggle}>${icon(playing ? "pause" : "play")}</button>
    </div>
    <div class="history">
      <div class="axis">
        ${Array.from({ length: 6 }, (_, i) => html`<span>${clock((duration * i) / 5)}</span>`)}
        <input type="range" min="0" max=${duration} step="1" value=${position - start} aria-label="Momento del encargo"
          aria-valuetext=${clock(position - start)} onInput=${(e) => seek(start + e.currentTarget.valueAsNumber)}/>
      </div>
      <div class="tracks">
        ${rows.map(
          ({ agent }, row) => html`<div class=${`person track ${agent}`}>
          <button class="who" onClick=${() => focus(agent)}>${NAME[agent]}</button>
          ${tracks[row].map(({ event, label, at, until }, index) => {
            const current = position >= at && (position < until || index === tracks[row].length - 1);
            const title = `${NAME[agent]} · ${clock(event.at - start)} · ${label} ${event.label ?? ""}`;
            return html`<button class=${`clip ${current ? "current" : at > position ? "future" : ""}`}
              aria-label=${title} title=${title} onClick=${() => seek(event.at)}
              style=${{ left: (100 * (at - start)) / duration + "%", width: (100 * (until - at)) / duration + "%" }}>
              <span>${label}</span>
            </button>`;
          })}
        </div>`,
        )}
        <div class="cursor" style=${{ left: (100 * (position - start)) / duration + "%" }}></div>
      </div>
    </div>
  </div>`;
}

export function Dashboard({ agents, info, entries, project, tools, models, focus, view, motion }) {
  const key = agents.join(" ");
  const history = useMemo(() => historyOf(entries, agents), [entries, key]);
  const { rows, start, last } = history;
  const active = agents.filter((a) => info?.[a]?.status === "working").length;
  const [now, setNow] = useState(Date.now);
  const [cursor, setCursor] = useState(null);
  const [playing, setPlaying] = useState(false);
  const end = Math.max(last ?? 0, active ? now : 0, (start ?? 0) + 1);
  const at = Math.min(end, Math.max(start ?? 0, cursor ?? end));
  const seek = (t) => {
    setCursor(t === null || t >= end ? null : t);
    setPlaying(false);
  };
  useEffect(() => {
    if (!active) return;
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [active]);
  useEffect(() => {
    if (!playing) return;
    const id = setInterval(() => setCursor((t) => Math.min(end, t + Math.max(100, Math.ceil((end - start) / 200)))), 100);
    return () => clearInterval(id);
  }, [playing, start, end]);
  useEffect(() => {
    if (playing && at >= end) seek(null);
  }, [playing, at, end]);
  const { counts, last: latest } = useMemo(() => snapshot(rows, at), [rows, at]);
  const toggle = () => {
    if (cursor === null) setCursor(start);
    setPlaying(!playing);
  };
  return html`<div class=${`up dashboard mode-${view}`}>
    <${Stats} active=${cursor === null ? active : Object.keys(latest).length} total=${agents.length}
      counts=${counts} start=${start ?? 0} end=${end} past=${cursor !== null}/>
    ${
      view !== "time" &&
      html`<${MapView} ...${{ rows, info, tools, project, models, focus }}
      past=${cursor !== null} last=${latest} animate=${motion && !!active && cursor === null}/>`
    }
    ${view === "flow" && cursor !== null && html`<button class="panel" onClick=${() => seek(null)}>${clock(at - start)} · Volver al presente</button>`}
    ${
      view !== "flow" &&
      (start != null
        ? html`<${Timeline} ...${{ rows, start, end, seek, playing, toggle, focus }}
      position=${at} live=${cursor === null}/>`
        : html`<div class="panel empty">
      ${info ? "Aún no hay actividad registrada." : "Elige tus IA y escribe un encargo. Aquí verás cómo avanza cada una."}
    </div>`)
    }
  </div>`;
}
