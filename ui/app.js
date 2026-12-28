import { html, render, useEffect, useRef, useState } from "./vendor/preact.js";
import { api, onEngine } from "./api.js";
import { Trial } from "./trial.js";
import { Confirm, Copies, Dialog, Diff, Handoff, Settings } from "./dialogs.js";
import { Icon, Mark } from "./icons.js";
import { Dashboard, Header, Rail, preferences } from "./panel.js";
import { Lane } from "./lane.js";
import { AGENTS, NAME, registerLocals, EMPTY_LANE, involved, isLocked, isMany, jobState, lanesOf, names, number, statusText } from "./text.js";
import { About, Update } from "./update.js";

const EMPTY = { version: null, settings: null, tools: null, models: {}, project: null, projects: [], jobs: [], current: null, entries: {} };

/** Las que eligió la última vez, para proponerlas en el siguiente encargo. */
const LAST_PICKED = "elegidas";
/** La versión con la que se abrió la última vez, para saber si se acaba de actualizar. */
const LAST_VERSION = "version";
const SIX_HOURS = 6 * 60 * 60 * 1000;

/** Para quién es el próximo mensaje mientras el usuario no elija: quienes ya están en ello. */
function firstPicked(info, team) {
  if (!isMany(team)) return team;
  const own = info ? involved(info) : [];
  const before = own.length ? own : (localStorage.getItem(LAST_PICKED) ?? "").split(" ");
  const picked = team.filter((agent) => before.includes(agent));
  return picked.length ? picked : team;
}

/** Aplica a la pantalla un aviso del motor. */
function reduce(state, event) {
  switch (event.type) {
    case "job": {
      const { job } = event;
      if (job.project !== state.project?.path) return state;
      const rest = state.jobs.filter((other) => other.id !== job.id);
      return { ...state, jobs: [job, ...rest].sort((a, b) => b.id - a.id) };
    }
    case "entry":
      if (event.job_id !== state.current) return state;
      return { ...state, entries: { ...state.entries, [event.entry.id]: event.entry } };
    case "removed": {
      const jobs = state.jobs.filter((job) => job.id !== event.job_id);
      const gone = state.current === event.job_id;
      return { ...state, jobs, current: gone ? null : state.current, entries: gone ? {} : state.entries };
    }
    case "models":
      return { ...state, models: { ...state.models, [event.agent]: event.models } };
    case "tool":
      return { ...state, tools: { ...state.tools, [event.agent]: event.tool } };
    default:
      return state;
  }
}

function App() {
  const [state, setState] = useState(EMPTY);
  const [error, setError] = useState(null);
  const [dialog, setDialog] = useState(null);
  const [conflicts, setConflicts] = useState({});
  const [draftPlan, setDraftPlan] = useState(null);
  const [removing, setRemoving] = useState([]);
  const [choices, setChoices] = useState({});
  const [appearance, setAppearance] = useState(preferences);
  const [systemDark, setSystemDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches);
  const dark = appearance.theme === "auto" ? systemDark : appearance.theme === "dark";
  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)");
    const change = () => setSystemDark(media.matches);
    media.addEventListener("change", change);
    return () => media.removeEventListener("change", change);
  }, []);
  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }, [dark]);
  const saveAppearance = (value) => {
    localStorage.setItem("vista", value.view);
    localStorage.setItem("tema", value.theme);
    localStorage.setItem("animar", value.motion ? "sí" : "no");
    setAppearance(value);
  };
  const [zoom, setZoom] = useState(null);
  const [release, setRelease] = useState(null);
  const [news, setNews] = useState(null);
  const { version, settings, tools, models, project, jobs, current } = state;
  const team = settings?.team ?? [];
  registerLocals(settings);
  const displayModels = { ...models };
  for (const agent of AGENTS) {
    if (agent.startsWith("local") && settings?.[agent]?.model) {
      displayModels[agent] = { own: { name: settings[agent].model } };
    }
  }
  const currentJob = jobs.find((job) => job.id === current);
  const info = currentJob && { ...Object.fromEntries(AGENTS.map((key) => [key, EMPTY_LANE])), ...currentJob };
  // Lo que se elige va con cada encargo; el que aún no existe, con su proyecto.
  const choice = { picked: firstPicked(info, team), split: true, ...choices[current ?? project?.path] };
  const choose = (choice, id = current ?? project.path) => setChoices((old) => ({ ...old, [id]: choice }));
  const patch = (changes) => setState((old) => ({ ...old, ...changes }));

  const attempt = async (work) => {
    try {
      setError(null);
      return await work();
    } catch (problem) {
      setError(String(problem));
    }
  };
  // Al recuperar el foco puede seguir en marcha la comprobación inicial.
  const detection = useRef(null);
  const detectTools = () => {
    detection.current ??= attempt(async () => {
      patch({ tools: await api.detectTools() });
      await api.askModels();
    }).finally(() => { detection.current = null; });
    return detection.current;
  };
  const findUpdate = async () => {
    const found = await api.findUpdate();
    setRelease(found);
    return found;
  };

  useEffect(() => {
    onEngine((event) => setState((old) => reduce(old, event)));
    attempt(async () => {
      const { version, settings, models, project, projects } = await api.start();
      patch({ version, settings, models, project, projects, jobs: project?.jobs ?? [] });
      const before = localStorage.getItem(LAST_VERSION);
      if (before && before !== version) setNews(`Unified ya está en la ${version}.`);
      localStorage.setItem(LAST_VERSION, version);
    });
    attempt(async () => patch({ tools: await api.locateTools() })).then(detectTools);
    // Se ofrece al abrir, pero no a quien ya está escribiendo: para eso queda en la barra lateral.
    let typing = false;
    addEventListener("keydown", () => (typing = true), { once: true });
    findUpdate().then((release) => release && !typing && setDialog((now) => now ?? { release }), () => {});
    const timer = setInterval(() => findUpdate().catch(() => {}), SIX_HOURS);
    return () => clearInterval(timer);
  }, []);

  // Al volver de la terminal, puede que ya esté instalado, con la sesión iniciada o con otro modelo.
  const allReady = tools && !tools.git_problem && team.every((agent) => tools[agent]?.state === "ready" && !tools[agent].sandbox_blocked);
  useEffect(() => {
    if (!tools) return;
    const onFocus = allReady ? api.askModels : detectTools;
    addEventListener("focus", onFocus);
    return () => removeEventListener("focus", onFocus);
  }, [tools, allReady]);

  useEffect(() => {
    const onKey = (event) => {
      if (document.querySelector("dialog[open]")) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "n") {
        event.preventDefault();
        select(null);
      }
    };
    const onClick = (event) => {
      const link = event.target.closest?.("a[href]");
      if (!link) return;
      event.preventDefault();
      attempt(() => api.openLink(link.href));
    };
    addEventListener("keydown", onKey);
    addEventListener("click", onClick);
    return () => (removeEventListener("keydown", onKey), removeEventListener("click", onClick));
  }, []);

  // El reparto propuesto se puede retocar antes de empezar.
  const planKey = info?.plan && `${current}/${info.plan.summary}`;
  useEffect(() => setDraftPlan(info?.plan?.tasks ?? null), [planKey]);

  const select = (id) => {
    setZoom(null);
    setDialog((open) => open === "projects" ? null : open);
    patch({ current: id, entries: {} });
    if (!id) return;
    attempt(async () => {
      const job = await api.job(id);
      const loaded = Object.fromEntries(job.entries.map((entry) => [entry.id, entry]));
      // Lo que haya llegado entretanto es más nuevo que lo cargado.
      setState((old) => (old.current === id ? { ...old, entries: { ...loaded, ...old.entries } } : old));
    });
  };

  const openProject = (path) =>
    attempt(async () => {
      const opened = await api.openProject(path);
      if (!opened) return;
      setZoom(null);
      setDialog(null);
      const projects = [opened.path, ...state.projects.filter((other) => other !== opened.path)];
      patch({ project: opened, projects, jobs: opened.jobs, current: null, entries: {} });
    });

  const clash = (agent, files) => setConflicts((old) => ({ ...old, [`${current}/${agent}`]: files }));

  const act = {
    detectTools,
    tune: (agent, change) => attempt(() => store({ ...settings, [agent]: { ...settings[agent], ...change } })),
    openSettings: () => setDialog("settings"),
    stop: (agent) => attempt(() => api.stop(current, agent)),
    review: (author, reviewer) => attempt(() => api.review(current, author, reviewer)),
    fix: (entry) => attempt(async () => {
      const changed = await api.reviewDiff(current, entry);
      if (changed.length) setDialog({ since: entry, files: changed });
      else await api.fix(current, entry);
    }),
    since: (entry) => setDialog({ since: entry }),
    retry: (agent, to) => {
      const lane = info[agent];
      if (to && lane.changes.length && ["message", "tasks"].includes(lane.order?.type)) {
        setDialog({ from: agent, to });
      } else attempt(() => api.retry(current, agent, to));
    },
    resolve: (agent) => (clash(agent, null), attempt(() => api.resolve(current, agent))),
    trial: (agents) => setDialog({ trial: agents }),
    apply: (agent) => attempt(async () => {
      const done = await api.apply(current, agent);
      clash(agent, done.result === "conflicts" ? done.files : null);
    }),
    undo: (entry) =>
      attempt(async () => {
        const done = await api.undo(current, entry);
        if (done.result === "conflicts") {
          throw `No se puede deshacer solo: después has cambiado las mismas líneas en ${done.files.join(", ")}.`;
        }
      }),
    discard: (agent) =>
      setDialog({
        confirm: `¿Descartar lo de ${NAME[agent]}?`,
        text: "Se pierden sus cambios que no estén en tu proyecto. Tu proyecto no se toca.",
        action: "Descartar",
        onConfirm: () => (clash(agent, null), attempt(() => api.discard(current, agent))),
      }),
    showDiff: (agent, entry, participants) => setDialog({ diff: agent, entry, participants }),
    editTask: (index, change) =>
      setDraftPlan((tasks) =>
        change ? tasks.map((task, i) => {
          if (change.stage && task.agent === tasks[index].agent) return { ...task, ...change };
          if (i !== index) return task;
          const destination = tasks.find((t) => t.agent === change.agent);
          return { ...task, ...change, stage: destination?.stage ?? task.stage };
        }) : tasks.filter((_, i) => i !== index),
      ),
  };

  const removeJob = (job) =>
    setDialog({
      confirm: "¿Borrar este encargo?",
      text: "Se borran la conversación y las copias de las IA. Lo que ya esté en tu proyecto se queda.",
      action: "Borrar",
      onConfirm: async () => {
        // Si el proyecto es enorme tarda unos segundos, sobre todo en Windows.
        if (current === job.id) select(null);
        setRemoving((ids) => [...ids, job.id]);
        await attempt(() => api.remove(job.id));
        keepDraft(job.id, "");
        setRemoving((ids) => ids.filter((id) => id !== job.id));
      },
    });

  const store = async (settings) => {
    await api.saveSettings({ ...settings, last_project: project?.path ?? null });
    patch({ settings });
  };

  const saveSettings = (settings) =>
    attempt(async () => {
      await store(settings);
      // Si ha añadido alguna, es para usarla: que salga marcada.
      if (String(settings.team) !== String(team)) (localStorage.removeItem(LAST_PICKED), setChoices({}));
      if (detection.current) detection.current.then(detectTools);
      else detectTools();
      return true;
    });

  // Con más de dos, solo las que pintan algo: las elegidas y las que ya han hecho algo o, si hay
  // un reparto por aprobar, las que tienen tareas.
  const lanesNow = () => {
    if (!isMany(team)) return info ? lanesOf(info, team) : team;
    const proposed = info?.plan && draftPlan?.map((task) => task.agent);
    if (proposed?.length) return AGENTS.filter((agent) => proposed.includes(agent) || info[agent].changes.length);
    const visible = new Set(team.filter((agent) => choice.picked.includes(agent)));
    if (info) lanesOf(info, team).forEach((agent) => visible.add(agent));
    return AGENTS.filter((agent) => visible.has(agent));
  };

  if (!settings) return error && html`<${Toast} text=${error} />`;
  const lanes = lanesNow();
  const view = appearance.view;
  const switchView = (view) => {
    setZoom(null);
    saveAppearance({ ...appearance, view });
  };
  const focus = (agent) => {
    setDialog(null);
    setZoom(agent);
  };
  const focused = lanes.includes(zoom) || (team.includes(zoom) && !info?.plan);
  const shown = focused ? [zoom] : lanes;
  const files = info ? AGENTS.filter((agent) => info[agent].changes.length) : [];
  const close = () => setDialog(null);
  // El reparto se edita en los carriles antes de empezar.
  const classic = focused || view === "chats" || info?.plan;
  const ready = info && !info.pipeline ? files.filter((agent) => !isLocked(info, agent)) : [];
  const trial = (style) => ready.length > 0 && html`<button class=${style} title=${"Ensayar lo de " + names(ready)} onClick=${() => act.trial(ready)}>
    ${info.alternatives && ready.length > 1 ? "Comparar" : "Ensayar"}
  </button>`;
  const copies = (after) => setDialog({ copies: true, after });
  const profile = project && settings.profiles?.[project.path];
  const lane = (agent) => html`<${Lane}
    key=${`${agent}/${current}`}
    agent=${agent}
    team=${team}
    info=${info}
    entries=${info ? Object.values(state.entries) : []}
    tool=${tools?.[agent]}
    models=${models[agent]}
    profile=${profile}
    settings=${settings[agent] ?? {}}
    proposal=${info?.plan && draftPlan}
    conflicts=${conflicts[`${current}/${agent}`]}
    zoomed=${focused}
    onZoom=${(focused || lanes.length > 2) && (() => setZoom(focused ? null : agent))}
    act=${act}
  />`;

  return html`
    <${Rail} ...${{ project, select, dark, release, open: setDialog }} hasChanges=${files.length > 0}
      toggleTheme=${() => saveAppearance({ ...appearance, theme: dark ? "light" : "dark" })} />
    <main>
      <${Header} ...${{ project, info, view, switchView, open: setDialog }} zoom=${focused} />
      ${classic ? html`
        <div class="lanes n${shown.length > 8 ? 6 : shown.length}">
        <div class="grid">${shown.map(lane)}</div>
        <p class="project-node" title=${project?.path}>
          <span>${project?.name ?? "Tu proyecto"}</span>
          ${trial("link")}
        </p>
      </div>
      ` : html`<${Dashboard} key=${current ?? project?.path} agents=${lanes.length ? lanes : team}
        ...${{ info, project, tools, models: displayModels, focus, view }} entries=${state.entries} motion=${appearance.motion} />`}
      ${!classic && files.length > 0 && html`<div class="changes-summary">
        <button class="quiet" onClick=${() => setDialog("files")}>Ver cambios de ${names(files)} ${Icon.right}</button>
        ${trial("primary")}
      </div>`}
      ${tools?.git_problem && html`<p class="notice" role="alert">${tools.git_problem}</p>`}
      ${!project
        ? html`<${OpenProject} onOpen=${() => openProject()} />`
        : info?.pipeline
          ? html`<${Stages} info=${info} cancel=${() => attempt(() => api.cancelStages(current))} />`
        : info?.plan
          ? html`<${PlanBar}
              plan=${info.plan}
              empty=${!draftPlan?.length}
              onDrop=${() => attempt(() => api.dropPlan(current))}
              onAll=${() => attempt(() => api.useAll(current))}
              onStart=${() => attempt(() => api.startPlan(current, draftPlan))}
            />`
          : html`<${Composer} key=${current ?? project.path} ...${{ project, info, tools, settings, choice, choose, attempt, select }}
              beforeSend=${!profile && copies} onHelp=${focus} />`}
    </main>
    ${error
      ? html`<${Toast} text=${error} onClose=${() => setError(null)} />`
      : news && html`<${Toast} text=${news} onClose=${() => setNews(null)} />`}
    ${dialog === "projects" && html`<${Dialog} title="Proyectos y encargos" onClose=${close}>
      <${Sidebar} ...${{ state, team, removing, release, select, openProject, removeJob, copies, openSettings: act.openSettings }}
        openUpdate=${() => setDialog({ release })} />
    <//>`}
    ${dialog === "team" && html`<${Dialog} title="Equipo" onClose=${close}>
      ${team.map(agent => html`<button class="team-row ${agent}" onClick=${() => focus(agent)}>
        <strong>${NAME[agent]}</strong> ${displayModels[agent]?.own?.name}
        ${info && statusText(info, agent)} ${Icon.right}
      </button>`)}
      <button onClick=${act.openSettings}>Configurar equipo</button>
    <//>`}
    ${dialog === "files" && html`<${Dialog} title="Archivos con cambios" onClose=${close} actions=${trial("primary")}>
      ${files.map(agent => html`<button class="team-row ${agent}" onClick=${() => act.showDiff(agent)}>
        <strong>${NAME[agent]}</strong> ${info[agent].changes.map(file => file.path).join(", ")} ${Icon.right}
      </button>`)}
    <//>`}
    ${dialog === "settings" &&
    html`<${Settings} ...${{ settings, tools, models, appearance }} onSave=${async (settings, next) => {
      if (!(await saveSettings(settings))) return false;
      saveAppearance(next);
      setZoom(null);
      return true;
    }} onClose=${() => setDialog((now) => (now === "settings" ? null : now))}
      about=${html`<${About} ...${{ version, release }} onFind=${findUpdate} onUpdate=${() => setDialog({ release })} />`} />`}
    ${dialog?.copies && html`<${Copies} sending=${!!dialog.after} ...${{ project, settings }} onClose=${close} onSave=${async (profile) => {
      await store({ ...settings, profiles: { ...settings.profiles, [project.path]: profile } });
      close();
      dialog.after?.();
    }} />`}
    ${dialog?.from && html`<${Handoff} ...${dialog} changes=${info[dialog.from].changes} onClose=${close}
      onStart=${(include) => (include ? api.handoff : api.retry)(current, dialog.from, dialog.to)} />`}
    ${dialog?.since && html`<${Diff} title="Cambios desde la revisión" onClose=${close}
      load=${() => dialog.files ? Promise.resolve(dialog.files) : api.reviewDiff(current, dialog.since)} />`}
    ${dialog?.trial && html`<${Trial} info=${info} agents=${dialog.trial} onClose=${close}
      onDone=${(picked) => { picked.forEach((a) => clash(a, null)); close(); }} />`}
    ${dialog?.release && html`<${Update} release=${dialog.release} version=${version} onClose=${() => setDialog(null)} />`}
    ${dialog?.confirm &&
    html`<${Confirm} title=${dialog.confirm} ...${dialog} onClose=${() => setDialog(null)} />`}
    ${dialog?.diff &&
    html`<${Diff}
      title=${dialog.entry ? `Lo que se pasó de ${names(dialog.participants ?? [dialog.diff])}` : `Cambios de ${NAME[dialog.diff]}`}
      load=${() => api.diff(current, dialog.diff, dialog.entry)}
      actions=${!dialog.entry && html`<${DiffActions} agent=${dialog.diff} info=${info} act=${act}
        onOpen=${() => attempt(() => api.openFolder(current, dialog.diff))} onDone=${() => setDialog(null)} />`}
      onClose=${() => setDialog((now) => (now?.diff ? null : now))}
    />`}
  `;
}

function DiffActions({ agent, info, act, onOpen, onDone }) {
  const locked = isLocked(info, agent) || !!info.pipeline;
  return html`
    <button class="quiet" onClick=${onOpen}>Abrir su copia</button>
    <button class="quiet" disabled=${locked} onClick=${() => act.discard(agent)}>Descartar…</button>
    <button class="primary" disabled=${locked} onClick=${() => (onDone(), act.apply(agent))}>Pasar a mi proyecto</button>
  `;
}

function Sidebar({ state, team, removing, release, select, openProject, removeJob, copies, openSettings, openUpdate }) {
  const { project, projects, jobs, current } = state;
  const menu = useRef();
  const choose = (path) => ((menu.current.open = false), openProject(path));
  return html`
    <aside>
      <details class="projects" ref=${menu}>
        <summary>
          <${Mark} lanes=${team.map((agent) => [agent])} />
          <span class="name">${project?.name ?? "Abrir un proyecto"}</span>
          ${Icon.chevrons}
        </summary>
        <div class="menu">
          ${projects.map(
            (path) => html`<button class="quiet" title=${path} aria-current=${path === project?.path ? "true" : null} onClick=${() => choose(path)}>
              ${path.split(/[\\/]/).pop()}<span class="where">${path}</span>
            </button>`,
          )}
          <button class="quiet" onClick=${() => choose()}>Abrir otra carpeta…</button>
        </div>
      </details>
      ${project && html`<button class="new" aria-current=${current ? null : "true"} onClick=${() => select(null)}>${Icon.plus}Nuevo encargo</button>`}
      <nav aria-label="Encargos">
        ${jobs.map((job) => html`<${JobRow} key=${job.id} job=${job} lanes=${lanesOf(job, team)} active=${job.id === current} removing=${removing.includes(job.id)} onSelect=${() => select(job.id)} onRemove=${() => removeJob(job)} />`)}
      </nav>
      <div class="foot">
        ${release && html`<button class="quiet" onClick=${openUpdate}>${Icon.download}Actualizar a la ${release.version}</button>`}
        ${project && html`<button class="quiet" onClick=${() => copies()}>${Icon.expand}Copias del proyecto</button>`}
        <button class="quiet" onClick=${openSettings}>${Icon.sliders}Ajustes</button>
      </div>
    </aside>
  `;
}

function JobRow({ job, lanes, active, removing, onSelect, onRemove }) {
  const status = lanes.map((agent) => `${NAME[agent]}: ${statusText(job, agent).toLowerCase()}`).join(". ");
  // El punto de la U se llena cuando lo que han hecho ya está en el proyecto.
  const joined =
    AGENTS.some((agent) => job[agent]?.report?.changed_files) && AGENTS.every((agent) => !job[agent]?.changes.length);
  return html`
    <div class="job">
      <button aria-current=${active ? "true" : null} title=${job.title} disabled=${removing} onClick=${onSelect}>
        <${Mark} lanes=${lanes.map((agent) => [agent, job[agent]?.status ?? "idle"])} joined=${joined} title=${status} />
        <span class="title">${job.title}</span>
        <span class="when">${removing ? "Borrando…" : jobState(job)}</span>
      </button>
      ${!removing && html`<button class="quiet remove" aria-label="Borrar el encargo «${job.title}»" onClick=${onRemove}>${Icon.trash}</button>`}
    </div>
  `;
}

const OpenProject = ({ onOpen }) => html`
  <div class="bar">
    <p>
      <strong>Elige la carpeta en la que vais a trabajar.</strong> Cada IA tendrá su propia copia: tu proyecto no cambia
      hasta que tú lo digas.
    </p>
    <button class="primary" onClick=${onOpen}>Abrir un proyecto</button>
  </div>
`;

function Stages({ info, cancel }) {
  const { current, tasks } = info.pipeline;
  const active = AGENTS.filter((agent) => tasks.some((task) => task.agent === agent && task.stage === current));
  const pending = AGENTS.filter((agent) => tasks.some((task) => task.agent === agent && task.stage > current));
  const failed = active.some((agent) => info[agent].status === "failed");
  return html`<div class="bar">
    <p><strong>${current === 7 ? "Revisión final" : "Etapa " + current} · ${names(active)}</strong>
      ${failed ? " Reintenta el turno fallido para continuar." : ""}
      ${pending.length ? " En espera de su turno, " + names(pending) + "." : ""}</p>
    ${(pending.length > 0 || failed) && html`<button onClick=${cancel}>Cancelar etapas pendientes</button>`}
  </div>`;
}

function PlanBar({ plan, empty, onDrop, onAll, onStart }) {
  const needed = AGENTS.filter((agent) => plan.tasks.some((task) => task.agent === agent));
  const enough = needed.length < plan.team.length;
  const who = plan.by ? NAME[plan.by] : "Tu IA local";
  const says = !enough
    ? "propone este reparto"
    : `cree que basta con ${needed.length === 1 ? names(needed) : `${number(needed.length)}: ${names(needed)}`}`;
  return html`
    <div class="bar">
      <p><strong>${who} ${says}.</strong> ${plan.summary}</p>
      <button onClick=${onDrop}>Descartar</button>
      ${enough && html`<button onClick=${onAll}>Usar las ${number(plan.team.length)} igualmente</button>`}
      <button class="primary" disabled=${empty} onClick=${onStart}>Empezar</button>
    </div>
  `;
}

/** Lo que se deja a medio escribir, por encargo o proyecto. Sigue ahí aunque se cierre Unified. */
const DRAFTS = "borradores";
const drafts = new Map(JSON.parse(localStorage.getItem(DRAFTS) ?? "[]"));
const keepDraft = (key, text) => {
  text ? drafts.set(key, text) : drafts.delete(key);
  localStorage.setItem(DRAFTS, JSON.stringify([...drafts]));
};

function Composer({ project, info, tools, settings, choice, choose, attempt, select, beforeSend, onHelp }) {
  const key = info?.id ?? project.path;
  const [text, setText] = useState(drafts.get(key) ?? "");
  const [sending, setSending] = useState(false);
  const area = useRef();
  useEffect(() => keepDraft(key, text), [text]);
  useEffect(() => {
    const el = area.current;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [text]);
  useEffect(() => area.current.focus(), []);

  const { team, planner } = settings;
  const split = choice.split;
  const picked = team.filter((agent) => choice.picked.includes(agent));
  const missing = picked.find((agent) => tools?.[agent]?.state === "missing");
  const busy = info && picked.find((agent) => isLocked(info, agent));
  const why = !tools
    ? "Un momento: comprobando tus programas…"
    : !picked.length
      ? "Elige al menos una."
      : missing
        ? html`Falta instalar el programa de ${NAME[missing]}:${" "}
            ${onHelp ? html`<button type="button" class="link" onClick=${() => onHelp(missing)}>ver los pasos</button>.` : "los pasos están arriba."}`
        : busy
          ? picked.length > 1
            ? "Espera a que acaben, o escribe solo a la que esté libre."
            : `Espera a que ${NAME[busy]} acabe, o páralo.`
          : null;
  const ready = !why && !sending && text.trim();

  const send = () => ready && (beforeSend ? beforeSend(submit) : submit());
  const submit = async () => {
    setSending(true);
    const id = await attempt(() => api.send(project.path, info?.id ?? null, picked, split, text));
    setSending(false);
    if (!id) return;
    setText("");
    // Tras un reparto siguen las que tengan tareas, que pueden ser menos.
    choose(isMany(team) && split && picked.length > 1 ? { split } : choice, id);
    if (!info) {
      if (isMany(team)) localStorage.setItem(LAST_PICKED, picked.join(" "));
      keepDraft(key, "");
      choose({}, key);
      select(id);
    }
  };
  const onKeyDown = (event) => {
    if (event.key !== "Enter" || event.shiftKey || event.isComposing) return;
    event.preventDefault();
    send();
  };

  const by = NAME[picked.includes(planner) ? planner : picked[0]];
  const hint = {
    one: `Solo lo recibe ${NAME[picked[0]]}.`,
    same: "Hacen lo mismo cada una por su lado, para que elijas.",
    split: settings.local
      ? "Primero, tu IA local mira si merece la pena repartirlo."
      : `${by} propone quién hace qué y luego trabajan a la vez.`,
  }[picked.length < 2 ? "one" : split ? "split" : "same"];

  return html`
    <form class="composer" onSubmit=${(event) => (event.preventDefault(), send())}>
      <textarea
        ref=${area}
        rows="1"
        value=${text}
        aria-label="Mensaje"
        placeholder=${info ? "Sigue con este encargo" : `¿Qué hay que hacer en ${project.name}?`}
        onInput=${(event) => setText(event.target.value)}
        onKeyDown=${onKeyDown}
      />
      <div class="controls">
        <${isMany(team) ? PickMany : PickTwo} ...${{ team, picked, split, choose }} />
        <p class="hint ${why ? "why" : ""}">${why ?? hint}</p>
        <button class="primary" disabled=${!ready}>Enviar</button>
      </div>
    </form>
  `;
}

const Radio = ({ name, label, checked, onPick }) => html`
  <label>
    <input type="radio" name=${name} checked=${checked} onChange=${onPick} />
    <span>${label}</span>
  </label>
`;

/** Con dos, las cuatro cosas que se pueden hacer. Con una, no hay nada que elegir. */
function PickTwo({ team, picked, split, choose }) {
  if (team.length < 2) return null;
  const both = picked.length > 1;
  return html`
    <div class="targets" role="radiogroup" aria-label="Para quién">
      <${Radio} name="target" label="Repartir" checked=${both && split} onPick=${() => choose({ picked: team, split: true })} />
      <${Radio} name="target" label="Las dos" checked=${both && !split} onPick=${() => choose({ picked: team, split: false })} />
      ${team.map(
        (agent) => html`<${Radio} name="target" label=${NAME[agent]} checked=${!both && picked[0] === agent}
          onPick=${() => choose({ picked: [agent], split })} />`,
      )}
    </div>
  `;
}

/** Con más, cuáles trabajan y si se lo reparten. */
function PickMany({ team, picked, split, choose }) {
  const toggle = (agent) => {
    const now = picked.includes(agent) ? picked.filter((other) => other !== agent) : [...picked, agent];
    choose({ picked: now, split });
  };
  return html`
    <div class="chips" role="group" aria-label="Para quién">
      ${team.map(
        (agent) => html`<label class=${agent}>
          <input type="checkbox" checked=${picked.includes(agent)} onChange=${() => toggle(agent)} />
          <span>${NAME[agent]}</span>
        </label>`,
      )}
    </div>
    ${picked.length > 1 &&
    html`<div class="targets" role="radiogroup" aria-label="Qué hacen">
      <${Radio} name="how" label="Repartir" checked=${split} onPick=${() => choose({ picked, split: true })} />
      <${Radio} name="how" label="Lo mismo" checked=${!split} onPick=${() => choose({ picked, split: false })} />
    </div>`}
  `;
}

const Toast = ({ text, onClose }) => html`
  <div class="toast" role="alert">
    <p>${text}</p>
    ${onClose && html`<button class="quiet" aria-label="Cerrar" onClick=${onClose}>${Icon.close}</button>`}
  </div>
`;

render(html`<${App} />`, document.body);
