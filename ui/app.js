import { html, render, useEffect, useRef, useState } from "./vendor/preact.js";
import { api, onEngine } from "./api.js";
import { Trial } from "./trial.js";
import { Confirm, Copies, Dialog, Diff, Handoff, Notice, Settings } from "./dialogs.js";
import { Icon, Mark } from "./icons.js";
import { Dashboard, Header, Rail, preferences } from "./panel.js";
import { Lane } from "./lane.js";
import { announce } from "./announce.js";
import { language, say, setLanguage, t } from "./i18n.js";
import { AGENTS, EMPTY_LANE, NAME, folderName, involved, isLocked, isMany, jobState, lanesOf, names, number, registerLocals, statusText } from "./text.js";
import { About, Update } from "./update.js";

const EMPTY = { version: null, settings: null, tools: null, models: {}, project: null, projects: [], missing: [], jobs: [], current: null, entries: {} };

/** Las que eligió la última vez, para proponerlas en el siguiente encargo. */
const LAST_PICKED = "elegidas";
/** La versión con la que se abrió la última vez, para saber si se acaba de actualizar. */
const LAST_VERSION = "version";
/** Los repartos retocados sin empezar, por encargo. */
const PLANS = "repartos";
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
  const [plans, setPlans] = useState(() => JSON.parse(localStorage.getItem(PLANS) ?? "{}"));
  const [applying, setApplying] = useState([]);
  const going = useRef(new Set());
  const wanted = useRef();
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
  useEffect(() => {
    const mark = () => document.documentElement.toggleAttribute("data-away", document.hidden || !document.hasFocus());
    const events = ["focus", "blur", "visibilitychange"];
    events.forEach((name) => addEventListener(name, mark));
    return () => events.forEach((name) => removeEventListener(name, mark));
  }, []);
  const saveAppearance = (value) => {
    localStorage.setItem("vista", value.view);
    localStorage.setItem("tema", value.theme);
    localStorage.setItem("animar", value.motion ? "sí" : "no");
    localStorage.setItem("avisar", value.notify ? "sí" : "no");
    setLanguage(value.language);
    setAppearance(value);
  };
  const [zoom, setZoom] = useState(null);
  const [release, setRelease] = useState(null);
  const [news, setNews] = useState(null);
  // Una buena noticia se va sola; un aviso de verdad, cuando lo cierre el usuario.
  const cheer = (text) => {
    setNews(text);
    setTimeout(() => setNews((now) => (now === text ? null : now)), 6000);
  };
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
      setError(say(String(problem)));
    }
  };
  // Dos clics seguidos en lo mismo cuentan como uno.
  const once = async (key, work) => {
    if (going.current.has(key)) return;
    going.current.add(key);
    await attempt(work);
    going.current.delete(key);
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
    document.documentElement.lang = language;
    api.speak(language);
    onEngine((event) => {
      if (event.type === "job") announce(event.job);
      setState((old) => reduce(old, event));
    });
    attempt(async () => {
      const { version, settings, models, project, projects, missing, warnings } = await api.start();
      patch({ version, settings, models, project, projects, missing, jobs: project?.jobs ?? [] });
      const before = localStorage.getItem(LAST_VERSION);
      if (before && before !== version) cheer(t`Unified ya está en la ${version}.`);
      if (warnings.length) setNews(warnings.map((warning) => say(warning)).join(" "));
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
      if (event.key === "Escape") setZoom(null);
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
  // Lo retocado sigue ahí al volver al encargo o al abrir Unified otro día.
  const edited = info?.plan && plans[current];
  const draftPlan = info?.plan ? (edited?.of === info.plan.summary ? edited.tasks : info.plan.tasks) : null;
  const keepPlan = (tasks) =>
    setPlans(({ [current]: _, ...rest }) => {
      const now = tasks ? { ...rest, [current]: { of: info.plan.summary, tasks } } : rest;
      localStorage.setItem(PLANS, JSON.stringify(now));
      return now;
    });

  // Al ampliar una conversación y al volver, el teclado va con ella.
  useEffect(() => {
    if (zoom) document.querySelector(`.lane.${zoom} .flow`)?.focus();
    else if (wanted.current && document.activeElement === document.body) {
      document.querySelector(`.node.${wanted.current}, .lane.${wanted.current} .zoom`)?.focus();
    }
    wanted.current = zoom;
  }, [zoom]);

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
      if (state.missing.includes(path)) return relocate(path);
      const opened = await api.openProject(path ?? null, t`Elige la carpeta del proyecto`);
      if (opened) enter(opened, [opened.path, ...state.projects.filter((other) => other !== opened.path)]);
    });
  const enter = (project, projects) => {
    setZoom(null);
    setDialog(null);
    patch({ project, projects, jobs: project.jobs, current: null, entries: {} });
  };
  /** Su carpeta ya no está donde estaba: que diga dónde. */
  const relocate = async (path) => {
    const opened = await api.relocate(path, t`¿Dónde está ahora «${folderName(path)}»?`);
    if (!opened) return;
    const { settings, projects, missing } = await api.start();
    patch({ settings, missing });
    enter(opened, projects);
  };

  // El choque es de lo que hay ahora en su copia: si la cambia o vuelve a trabajar, deja de contar.
  const moment = (lane) => `${lane.workspace?.head} ${lane.since}`;
  const clash = async (agent, files) => {
    const of = files && moment((await api.job(current))[agent]);
    setConflicts((old) => ({ ...old, [`${current}/${agent}`]: files && { files, of } }));
  };
  const clashOf = (agent) => {
    const found = info && conflicts[`${current}/${agent}`];
    return found && found.of === moment(info[agent]) ? found.files : null;
  };

  const act = {
    detectTools,
    tune: (agent, change) => attempt(() => store({ ...settings, [agent]: { ...settings[agent], ...change } })),
    openSettings: () => setDialog("settings"),
    stop: (agent) => attempt(() => api.stop(current, agent)),
    review: (author, reviewer) => once(`review/${author}/${reviewer}`, () => api.review(current, author, reviewer)),
    fix: (entry) => once(`fix/${entry}`, async () => {
      const changed = await api.reviewDiff(current, entry);
      if (changed.length) setDialog({ since: entry, files: changed });
      else await api.fix(current, entry);
    }),
    since: (entry) => setDialog({ since: entry }),
    retry: (agent, to) => {
      const lane = info[agent];
      if (to && lane.changes.length && ["message", "tasks"].includes(lane.order?.type)) {
        setDialog({ from: agent, to });
      } else once(`retry/${agent}`, () => api.retry(current, agent, to));
    },
    resolve: (agent) => once(`resolve/${agent}`, async () => {
      await api.resolve(current, agent);
      clash(agent, null);
    }),
    trial: (agents) => setDialog({ trial: agents }),
    apply: async (agent) => {
      const mine = `${current}/${agent}`;
      setNews(null);
      setApplying((all) => [...all, mine]);
      await once(`apply/${mine}`, async () => {
        const { result, files } = await api.apply(current, agent);
        await clash(agent, result === "conflicts" ? files : null);
        // En el panel no se ve su conversación, que es donde se cuenta.
        if (result === "conflicts") setZoom((now) => (view === "chats" ? now : agent));
        else if (result === "nothing") cheer(t`No hay nada que pasar: lo de ${NAME[agent]} ya está en tu proyecto.`);
        else if (view !== "chats") cheer(t`Lo de ${NAME[agent]} ya está en tu proyecto.`);
      });
      setApplying((all) => all.filter((one) => one !== mine));
    },
    undo: (entry) =>
      once(`undo/${entry}`, async () => {
        const done = await api.undo(current, entry);
        if (done.result === "conflicts") {
          throw t`No se puede deshacer solo: después has cambiado las mismas líneas en ${done.files.join(", ")}.`;
        }
      }),
    discard: (agent) =>
      setDialog({
        confirm: t`¿Descartar lo de ${NAME[agent]}?`,
        text: t`Se pierden sus cambios que no estén en tu proyecto. Tu proyecto no se toca.`,
        action: t`Descartar`,
        onConfirm: () => (clash(agent, null), attempt(() => api.discard(current, agent))),
      }),
    showDiff: (agent, entry, participants) => setDialog({ diff: agent, entry, participants }),
    editTask: (index, change) =>
      keepPlan(
        change ? draftPlan.map((task, i) => {
          if (change.stage && task.agent === draftPlan[index].agent) return { ...task, ...change };
          if (i !== index) return task;
          const destination = draftPlan.find((t) => t.agent === change.agent);
          return { ...task, ...change, stage: destination?.stage ?? task.stage };
        }) : draftPlan.filter((_, i) => i !== index),
      ),
  };

  const removeJob = (job) =>
    setDialog({
      confirm: t`¿Borrar este encargo?`,
      text: t`Se borran la conversación y las copias de las IA. Lo que ya esté en tu proyecto se queda.`,
      action: t`Borrar`,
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

  const rename = (job, title) => title.trim() && title !== job.title && attempt(() => api.rename(job.id, title));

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
  const trial = (style) => ready.length > 0 && html`<button class=${style} title=${t`Ensayar lo de ${names(ready)}`} onClick=${() => act.trial(ready)}>
    ${info.alternatives && ready.length > 1 ? t`Comparar` : t`Ensayar`}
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
    conflicts=${clashOf(agent)}
    applying=${applying.includes(`${current}/${agent}`)}
    zoomed=${focused}
    onZoom=${(focused || lanes.length > 2) && (() => setZoom(focused ? null : agent))}
    act=${act}
  />`;

  const pending = AGENTS.filter((agent) => applying.includes(`${current}/${agent}`));
  const toast = error
    ? html`<${Toast} text=${error} onClose=${() => setError(null)} />`
    : news && html`<${Toast} text=${news} onClose=${() => setNews(null)} />`;
  const decide = (work) => () => once("plan", async () => (await work(), keepPlan(null)));

  return html`<${Notice.Provider} value=${toast}>
    <${Rail} ...${{ project, select, dark, release, open: setDialog }} hasChanges=${files.length > 0}
      toggleTheme=${() => saveAppearance({ ...appearance, theme: dark ? "light" : "dark" })} />
    <main>
      <${Header} ...${{ project, info, view, switchView, open: setDialog }} zoom=${focused} />
      ${classic ? html`
        <div class="lanes n${shown.length > 8 ? 6 : shown.length}">
        <div class="grid">${shown.map(lane)}</div>
        <p class="project-node" title=${project?.path}>
          <span>${project?.name ?? t`Tu proyecto`}</span>
          ${trial("link")}
        </p>
      </div>
      ` : html`<${Dashboard} key=${current ?? project?.path} agents=${lanes.length ? lanes : team}
        ...${{ info, project, tools, models: displayModels, focus, view }} entries=${state.entries} motion=${appearance.motion} />`}
      ${!classic && files.length > 0 && html`<div class="changes-summary">
        <button class="quiet" onClick=${() => setDialog("files")}>${t`Ver cambios de ${names(files)}`} ${Icon.right}</button>
        ${trial("primary")}
        ${pending.length > 0 && html`<span class="muted" role="status">${t`Pasando lo de ${names(pending)}…`}</span>`}
      </div>`}
      ${tools?.git_problem && html`<p class="notice" role="alert">${tools.git_problem}</p>`}
      ${!project
        ? html`<${OpenProject} onOpen=${() => openProject()}
            lost=${state.missing.includes(settings.last_project) && settings.last_project} onFind=${openProject} />`
        : info?.pipeline
          ? html`<${Stages} info=${info} cancel=${() => attempt(() => api.cancelStages(current))} />`
        : info?.plan
          ? html`<${PlanBar}
              plan=${info.plan}
              empty=${!draftPlan?.length}
              onDrop=${decide(() => api.dropPlan(current))}
              onAll=${decide(() => api.useAll(current))}
              onStart=${decide(() => api.startPlan(current, draftPlan))}
            />`
          : html`<${Composer} key=${current ?? project.path} ...${{ project, info, tools, settings, choice, choose, attempt, select }}
              beforeSend=${!profile && copies} onHelp=${focus} />`}
    </main>
    ${!dialog && toast}
    ${dialog === "projects" && html`<${Dialog} title=${t`Proyectos y encargos`} onClose=${close}>
      <${Sidebar} ...${{ state, team, removing, release, select, openProject, rename, removeJob, copies, openSettings: act.openSettings }}
        openUpdate=${() => setDialog({ release })} />
    <//>`}
    ${dialog === "team" && html`<${Dialog} title=${t`Equipo`} onClose=${close}>
      ${team.map(agent => html`<button class="team-row ${agent}" onClick=${() => focus(agent)}>
        <strong>${NAME[agent]}</strong> ${displayModels[agent]?.own?.name}
        ${info && statusText(info, agent)} ${Icon.right}
      </button>`)}
      <button onClick=${act.openSettings}>${t`Configurar equipo`}</button>
    <//>`}
    ${dialog === "files" && html`<${Dialog} title=${t`Archivos con cambios`} onClose=${close} actions=${trial("primary")}>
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
    ${dialog?.since && html`<${Diff} title=${t`Cambios desde la revisión`} onClose=${close}
      load=${() => dialog.files ? Promise.resolve(dialog.files) : api.reviewDiff(current, dialog.since)} />`}
    ${dialog?.trial && html`<${Trial} info=${info} agents=${dialog.trial} onClose=${close}
      onDone=${(picked) => { picked.forEach((a) => clash(a, null)); close(); }} />`}
    ${dialog?.release && html`<${Update} release=${dialog.release} version=${version} onClose=${() => setDialog(null)} />`}
    ${dialog?.confirm &&
    html`<${Confirm} title=${dialog.confirm} ...${dialog} onClose=${() => setDialog(null)} />`}
    ${dialog?.diff &&
    html`<${Diff}
      title=${dialog.entry ? t`Lo que se pasó de ${names(dialog.participants ?? [dialog.diff])}` : t`Cambios de ${NAME[dialog.diff]}`}
      load=${() => api.diff(current, dialog.diff, dialog.entry)}
      actions=${!dialog.entry && html`<${DiffActions} agent=${dialog.diff} info=${info} act=${act}
        onOpen=${() => attempt(() => api.openFolder(current, dialog.diff))} onDone=${() => setDialog(null)} />`}
      onClose=${() => setDialog((now) => (now?.diff ? null : now))}
    />`}
  <//>`;
}

function DiffActions({ agent, info, act, onOpen, onDone }) {
  const locked = isLocked(info, agent) || !!info.pipeline;
  return html`
    <button class="quiet" onClick=${onOpen}>${t`Abrir su copia`}</button>
    <button class="quiet" disabled=${locked} onClick=${() => act.discard(agent)}>${t`Descartar…`}</button>
    <button class="primary" disabled=${locked} onClick=${() => (onDone(), act.apply(agent))}>${t`Pasar a mi proyecto`}</button>
  `;
}

function Sidebar({ state, team, removing, release, select, openProject, rename, removeJob, copies, openSettings, openUpdate }) {
  const { project, projects, missing, jobs, current } = state;
  const [search, setSearch] = useState("");
  const plain = (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const words = plain(search).split(/\s+/);
  const found = jobs.filter((job) => words.every((word) => plain(job.title).includes(word)));
  const menu = useRef();
  const choose = (path) => ((menu.current.open = false), openProject(path));
  return html`
    <aside>
      <details class="projects" ref=${menu}>
        <summary>
          <${Mark} lanes=${team.map((agent) => [agent])} />
          <span class="name">${project?.name ?? t`Abrir un proyecto`}</span>
          ${Icon.chevrons}
        </summary>
        <div class="menu">
          ${projects.map(
            (path) => html`<button class="quiet" title=${path} aria-current=${path === project?.path ? "true" : null} onClick=${() => choose(path)}>
              ${folderName(path)}<span class="where">${missing.includes(path) ? t`No está donde estaba. Pulsa para buscarla` : path}</span>
            </button>`,
          )}
          <button class="quiet" onClick=${() => choose()}>${t`Abrir otra carpeta…`}</button>
        </div>
      </details>
      ${project && html`<button class="new" aria-current=${current ? null : "true"} onClick=${() => select(null)}>${Icon.plus}${t`Nuevo encargo`}</button>`}
      ${jobs.length > 5 && html`<input type="search" value=${search} aria-label=${t`Buscar un encargo`} placeholder=${t`Buscar un encargo`}
        onInput=${(e) => setSearch(e.target.value)} />`}
      <nav aria-label=${t`Encargos`}>
        ${!found.length && jobs.length > 0 && html`<p class="notice" role="status">${t`Ningún encargo se llama así.`}</p>`}
        ${found.map((job) => html`<${JobRow} key=${job.id} job=${job} lanes=${lanesOf(job, team)} active=${job.id === current} removing=${removing.includes(job.id)} onSelect=${() => select(job.id)} onRename=${(title) => rename(job, title)} onRemove=${() => removeJob(job)} />`)}
      </nav>
      <div class="foot">
        ${release && html`<button class="quiet" onClick=${openUpdate}>${Icon.download}${t`Actualizar a la ${release.version}`}</button>`}
        ${project && html`<button class="quiet" onClick=${() => copies()}>${Icon.expand}${t`Copias del proyecto`}</button>`}
        <button class="quiet" onClick=${openSettings}>${Icon.sliders}${t`Ajustes`}</button>
      </div>
    </aside>
  `;
}

function JobRow({ job, lanes, active, removing, onSelect, onRename, onRemove }) {
  const [naming, setNaming] = useState(false);
  const status = lanes.map((agent) => `${NAME[agent]}: ${statusText(job, agent).toLowerCase()}`).join(". ");
  // El punto de la U se llena cuando lo que han hecho ya está en el proyecto.
  const joined =
    AGENTS.some((agent) => job[agent]?.report?.changed_files) && AGENTS.every((agent) => !job[agent]?.changes.length);
  const finish = (event) => {
    event.preventDefault();
    onRename(event.target.elements[0].value);
    setNaming(false);
  };
  const onKeyDown = (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault(); // Que no cierre también el diálogo.
    setNaming(false);
  };
  if (naming) {
    return html`<form class="naming" onSubmit=${finish}>
      <input value=${job.title} aria-label=${t`Nombre del encargo`} ref=${(el) => el?.matches(":focus") || el?.select()} onKeyDown=${onKeyDown} />
      <button class="quiet">${t`Guardar`}</button>
    </form>`;
  }
  return html`
    <div class="job">
      <button aria-current=${active ? "true" : null} title=${job.title} disabled=${removing} onClick=${onSelect}>
        <${Mark} lanes=${lanes.map((agent) => [agent, job[agent]?.status ?? "idle"])} joined=${joined} title=${status} />
        <span class="title">${job.title}</span>
        <span class="when">${removing ? t`Borrando…` : jobState(job)}</span>
      </button>
      ${!removing && html`<button class="quiet remove rename" title=${t`Cambiar el nombre`} aria-label=${t`Cambiar el nombre de «${job.title}»`} onClick=${() => setNaming(true)}>${Icon.pencil}</button>
        <button class="quiet remove" title=${t`Borrar`} aria-label=${t`Borrar el encargo «${job.title}»`} onClick=${onRemove}>${Icon.trash}</button>`}
    </div>
  `;
}

const OpenProject = ({ onOpen, lost, onFind }) => html`
  <div class="bar">
    <p>
      <strong>${t`Elige la carpeta en la que vais a trabajar.`}</strong> ${t`Cada IA tendrá su propia copia: tu proyecto no cambia hasta que tú lo digas.`}
    </p>
    ${lost && html`<button title=${lost} onClick=${() => onFind(lost)}>${t`Buscar «${folderName(lost)}», que ya no está donde estaba…`}</button>`}
    <button class="primary" onClick=${onOpen}>${t`Abrir un proyecto`}</button>
  </div>
`;

function Stages({ info, cancel }) {
  const { current, tasks } = info.pipeline;
  const active = AGENTS.filter((agent) => tasks.some((task) => task.agent === agent && task.stage === current));
  const pending = AGENTS.filter((agent) => tasks.some((task) => task.agent === agent && task.stage > current));
  const failed = active.some((agent) => info[agent].status === "failed");
  return html`<div class="bar">
    <p><strong>${current === 7 ? t`Revisión final` : t`Etapa ${current}`} · ${names(active)}</strong>
      ${failed && html` ${t`Reintenta el turno fallido para continuar.`}`}
      ${pending.length > 0 && html` ${t`En espera de su turno: ${names(pending)}.`}`}</p>
    ${(pending.length > 0 || failed) && html`<button onClick=${cancel}>${t`Cancelar etapas pendientes`}</button>`}
  </div>`;
}

function PlanBar({ plan, empty, onDrop, onAll, onStart }) {
  const needed = AGENTS.filter((agent) => plan.tasks.some((task) => task.agent === agent));
  const enough = needed.length < plan.team.length;
  const who = plan.by ? NAME[plan.by] : t`Tu IA local`;
  const chosen = needed.length === 1 ? names(needed) : `${number(needed.length)}: ${names(needed)}`;
  const says = enough ? t`${who} cree que basta con ${chosen}.` : t`${who} propone este reparto.`;
  return html`
    <div class="bar">
      <p><strong>${says}</strong> ${say(plan.summary)}</p>
      <button onClick=${onDrop}>${t`Descartar`}</button>
      ${enough && html`<button onClick=${onAll}>${t`Usar las ${number(plan.team.length)} igualmente`}</button>`}
      <button class="primary" disabled=${empty} onClick=${onStart}>${t`Empezar`}</button>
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
  const busySending = useRef(false);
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
    ? t`Un momento: comprobando tus programas…`
    : !picked.length
      ? t`Elige al menos una.`
      : missing
        ? html`${t`Falta instalar el programa de ${NAME[missing]}.`}
            <button type="button" class="link" onClick=${() => onHelp(missing)}>${t`Ver los pasos`}</button>`
        : busy
          ? picked.length > 1
            ? t`Espera a que acaben, o escribe solo a la que esté libre.`
            : t`Espera a que ${NAME[busy]} acabe, o páralo.`
          : null;
  const ready = !why && !sending && text.trim();

  const send = () => ready && (beforeSend ? beforeSend(submit) : submit());
  const submit = async () => {
    if (busySending.current) return;
    busySending.current = true;
    setSending(true);
    const id = await attempt(() => api.send(project.path, info?.id ?? null, picked, split, text));
    busySending.current = false;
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
    one: t`Solo lo recibe ${NAME[picked[0]]}.`,
    same: t`Hacen lo mismo cada una por su lado, para que elijas.`,
    split: settings.local
      ? t`Primero, tu IA local mira si merece la pena repartirlo.`
      : t`${by} propone quién hace qué y luego trabajan a la vez.`,
  }[picked.length < 2 ? "one" : split ? "split" : "same"];

  return html`
    <form class="composer" onSubmit=${(event) => (event.preventDefault(), send())}>
      <textarea
        ref=${area}
        rows="1"
        value=${text}
        aria-label=${t`Mensaje`}
        placeholder=${info ? t`Sigue con este encargo` : t`¿Qué hay que hacer en ${project.name}?`}
        onInput=${(event) => setText(event.target.value)}
        onKeyDown=${onKeyDown}
      />
      <div class="controls">
        <${isMany(team) ? PickMany : PickTwo} ...${{ team, picked, split, choose }} />
        <p class="hint ${why ? "why" : ""}">${why ?? hint}</p>
        <button class="primary" disabled=${!ready}>${t`Enviar`}</button>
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
    <div class="targets" role="radiogroup" aria-label=${t`Para quién`}>
      <${Radio} name="target" label=${t`Repartir`} checked=${both && split} onPick=${() => choose({ picked: team, split: true })} />
      <${Radio} name="target" label=${t`Las dos`} checked=${both && !split} onPick=${() => choose({ picked: team, split: false })} />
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
    <div class="chips" role="group" aria-label=${t`Para quién`}>
      ${team.map(
        (agent) => html`<label class=${agent}>
          <input type="checkbox" checked=${picked.includes(agent)} onChange=${() => toggle(agent)} />
          <span>${NAME[agent]}</span>
        </label>`,
      )}
    </div>
    ${picked.length > 1 &&
    html`<div class="targets" role="radiogroup" aria-label=${t`Qué hacen`}>
      <${Radio} name="how" label=${t`Repartir`} checked=${split} onPick=${() => choose({ picked, split: true })} />
      <${Radio} name="how" label=${t`Lo mismo`} checked=${!split} onPick=${() => choose({ picked, split: false })} />
    </div>`}
  `;
}

const Toast = ({ text, onClose }) => html`
  <div class="toast" role="alert">
    <p>${text}</p>
    ${onClose && html`<button class="quiet" aria-label=${t`Cerrar`} onClick=${onClose}>${Icon.close}</button>`}
  </div>
`;

render(html`<${App} />`, document.body);
