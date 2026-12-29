import { html, useEffect, useMemo, useState } from "./vendor/preact.js";
import { NAME, clock, statusText } from "./text.js";
import { describe, historyOf, scaleOf, segments, snapshot } from "./activity.js";
import { choice, t } from "./i18n.js";
import { Icon } from "./icons.js";

export const views = { panel: t`Panel`, flow: t`Flujo`, time: t`Tiempo`, chats: t`Chats` };

export function preferences() {
  const view = localStorage.getItem("vista");
  const theme = localStorage.getItem("tema");
  return {
    view: Object.hasOwn(views, view) ? view : "panel",
    theme: ["light", "dark"].includes(theme) ? theme : "auto",
    motion: localStorage.getItem("animar") !== "no",
    notify: localStorage.getItem("avisar") !== "no",
    language: choice,
  };
}

export function Appearance({ value, change }) {
  const field = (key) => (e) => change({ ...value, [key]: e.target.value });
  return html`<fieldset>
    <legend>${t`Apariencia`}</legend>
    <div class="pair">
      <label>${t`Vista de trabajo`}
        <select value=${value.view} onChange=${field("view")}>
          ${Object.entries(views).map(([v, name]) => html`<option value=${v}>${name}</option>`)}
        </select>
      </label>
      <label>${t`Tema`}
        <select value=${value.theme} onChange=${field("theme")}>
          <option value="auto">${t`Sistema`}</option><option value="light">${t`Claro`}</option><option value="dark">${t`Oscuro`}</option>
        </select>
      </label>
      <label>${t`Idioma`}
        <select value=${value.language} onChange=${field("language")}>
          <option value="auto">${t`Sistema`}</option><option value="es">Español</option><option value="en">English</option>
        </select>
      </label>
    </div>
    <label class="inline"><input type="checkbox" checked=${value.motion}
      onChange=${(e) => change({ ...value, motion: e.target.checked })} /> ${t`Animar las conexiones de las IA activas`}</label>
    <label class="inline"><input type="checkbox" checked=${value.notify}
      onChange=${(e) => change({ ...value, notify: e.target.checked })} /> ${t`Avisarme cuando acaben si estoy en otra ventana`}</label>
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
  return html`<nav class="up rail" aria-label=${t`Navegación`}>
    ${logo}
    ${button(t`Proyectos y encargos`, icon("folder"), () => open("projects"))}
    ${project && button(t`Nuevo encargo`, Icon.plus, () => select(null))}
    <div class="sep"></div>
    ${button(t`Equipo`, icon("team"), () => open("team"))}
    ${hasChanges && button(t`Archivos con cambios`, icon("read"), () => open("files"))}
    <div class="spacer"></div>
    ${release && button(t`Actualizar Unified`, Icon.download, () => open({ release }))}
    ${button(dark ? t`Modo claro` : t`Modo oscuro`, icon(dark ? "sun" : "moon"), toggleTheme)}
    ${button(t`Ajustes`, Icon.sliders, () => open("settings"))}
  </nav>`;
}

export function Header({ project, info, view, switchView, zoom, open }) {
  const title = info?.title || (project ? t`Nuevo encargo` : t`Abre un proyecto`);
  return html`<div class="up head">
    <div class="headline">
      <button class="crumb" onClick=${() => open("projects")}>${icon("folder")} ${project?.name ?? t`Proyectos`} ${Icon.chevrons}</button>
      <h1 title=${title}>${title}</h1>
    </div>
    ${zoom && html`<button class="back" onClick=${() => switchView(view)}>${Icon.left} ${t`Volver`}</button>`}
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

function Stats({ active, total, counts, scale, past }) {
  const stat = (key, name, value, color, chart) => html`<div class="stat" style=${{ "--c": color }}>
    <div><div class="row">${icon(key)}${name}</div><div class="v">${value}</div></div>${chart}
  </div>`;
  const bars = (times) => {
    const bins = Array(12).fill(0);
    for (const t of times) bins[Math.min(11, Math.floor((12 * scale.at(t)) / scale.length))]++;
    const tall = 28 / Math.max(1, ...bins);
    return html`<svg class="chart" viewBox="0 0 72 32" fill="var(--c)" aria-hidden="true">
      ${bins.map((n, i) => html`<rect x=${i * 6} y=${30 - n * tall} width="4" height=${n * tall} rx="1"/>`)}
    </svg>`;
  };
  return html`<div class="stats number">
    ${stat(
      "team",
      past ? t`IA con actividad` : t`IA activas`,
      `${active} / ${total}`,
      "#5279fa",
      html`
      <svg class="chart ring" viewBox="0 0 42 42" aria-hidden="true">
        <circle cx="21" cy="21" r="16" stroke="var(--line)" stroke-width="4" fill="none"/>
        <circle cx="21" cy="21" r="16" pathLength="100" stroke="var(--c)" stroke-width="4" fill="none"
          stroke-dasharray=${`${(100 * active) / total} 100`} transform="rotate(-90 21 21)"/>
      </svg>`,
    )}
    ${stat("read", t`Lecturas`, counts.read.length, "#9464dc", bars(counts.read))}
    ${stat("edit", t`Ediciones`, counts.edit.length, "#ed7852", bars(counts.edit))}
    ${stat("command", t`Comandos`, counts.command.length, "#119d96", bars(counts.command))}
  </div>`;
}

const actionState = { read: t`Leyendo`, edit: t`Editando`, command: t`Ejecutando`, search: t`Buscando`, web: t`Consultando` };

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
    let state = t`Disponible`;
    if (past) state = event ? describe(event) : t`Sin actividad`;
    else if (running) state = actionState[event.kind] ?? t`Trabajando`;
    else if (lane && lane.status !== "idle") state = statusText(info, agent);
    else if (missing) state = t`Configurar`;
    else if (!tool) state = t`Comprobando`;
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
            style=${{ animationDelay: `${-i * 0.55}s` }}/>`
          }
        </g>`;
      })}
    </svg>
    <div class="hub"><div class="heart">${logo}</div><b title=${project?.path}>${project?.name ?? "Unified"}</b></div>
    ${nodes.map(
      ({ agent, x, y, state, sub, attention }) => html`<button class=${`person node ${agent}`}
      title=${t`${NAME[agent]} · ${state} · ${sub} — Abrir conversación actual`}
      style=${{ left: x + "%", top: y + "%" }} onClick=${() => focus(agent)}>
      <span class="badge"><svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">${marks[agent] ?? marks.local}</svg></span>
      <span class="identity"><span class="agentname">${NAME[agent]}</span>
        ${sub !== state && html`<span class="what">${sub}</span>`}</span>
      <span class=${attention ? "state ask" : "state"}>${state}</span>
    </button>`,
    )}
  </div>`;
}

function Timeline({ rows, start, end, scale, position, seek, playing, toggle, focus, live }) {
  const duration = end - start;
  const tracks = useMemo(() => rows.map(({ own }) => segments(own, start, end, scale.at)), [rows, start, end]);
  const place = (t) => (100 * scale.at(t)) / scale.length + "%";
  // Con las flechas se va de un evento a otro; con el ratón, a donde sea.
  const onKeyDown = (event) => {
    const step = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const times = tracks.flat().map((clip) => clip.event.at).sort((a, b) => step * (a - b));
    seek(times.find((t) => step * (t - position) > 0) ?? (step > 0 ? null : start));
  };
  const playLabel = playing ? t`Pausar reproducción` : t`Reproducir actividad`;
  return html`<div class="panel timeline">
    <div class="row clocktop">
      <h2 title=${t`Cada tramo muestra el último evento registrado hasta el siguiente.`}>${t`Actividad`}</h2>
      <span class="number muted sm">${clock(position - start)} / ${clock(duration)}</span>
      <button class="end live" disabled=${live} onClick=${() => seek(null)}>${live ? t`Último estado` : t`Volver al presente`}</button>
      <button title=${playLabel} aria-label=${playLabel} onClick=${toggle}>${icon(playing ? "pause" : "play")}</button>
    </div>
    <div class="history">
      <div class="axis">
        ${Array.from({ length: 6 }, (_, i) => html`<span>${clock(scale.time((scale.length * i) / 5) - start)}</span>`)}
        <input type="range" min="0" max=${scale.length} step="1" value=${scale.at(position)} onKeyDown=${onKeyDown} aria-label=${t`Momento del encargo`}
          aria-valuetext=${clock(position - start)} onInput=${(e) => seek(Math.round(scale.time(e.currentTarget.valueAsNumber)))}/>
      </div>
      <div class="tracks">
        ${rows.map(
          ({ agent }, row) => html`<div class=${`person track ${agent}`}>
          <button class="who" onClick=${() => focus(agent)}>${NAME[agent]}</button>
          ${tracks[row].map(({ event, label, at, until }, index) => {
            const current = position >= at && (position < until || index === tracks[row].length - 1);
            const title = `${NAME[agent]} · ${clock(event.at - start)} · ${label} ${event.label ?? ""}`;
            return html`<button tabindex="-1" class=${`clip ${current ? "current" : at > position ? "future" : ""}`}
              aria-label=${title} title=${title} onClick=${() => seek(event.at)}
              style=${{ left: place(at), width: (100 * (scale.at(until) - scale.at(at))) / scale.length + "%" }}>
              <span>${label}</span>
            </button>`;
          })}
        </div>`,
        )}
        <div class="cursor" style=${{ left: place(position) }}></div>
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
  const scale = useMemo(() => scaleOf(rows, start ?? 0, end), [rows, start, end]);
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
    const id = setInterval(() => setCursor((t) => Math.round(scale.time(Math.min(scale.length, scale.at(t) + Math.max(100, scale.length / 200))))), 100);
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
      counts=${counts} scale=${scale} past=${cursor !== null}/>
    ${
      view !== "time" &&
      html`<${MapView} ...${{ rows, info, tools, project, models, focus }}
      past=${cursor !== null} last=${latest} animate=${motion && !!active && cursor === null}/>`
    }
    ${view === "flow" && cursor !== null && html`<button class="panel" onClick=${() => seek(null)}>${t`${clock(at - start)} · Volver al presente`}</button>`}
    ${
      view !== "flow" &&
      (start != null
        ? html`<${Timeline} ...${{ rows, start, end, scale, seek, playing, toggle, focus }}
      position=${at} live=${cursor === null}/>`
        : html`<div class="panel empty">
      ${info ? t`Aún no hay actividad registrada.` : t`Elige tus IA y escribe un encargo. Aquí verás cómo avanza cada una.`}
    </div>`)
    }
  </div>`;
}
