// Órdenes al motor. Cada una es una función de `app/src/main.rs`.
const { invoke } = window.__TAURI__.core;

const on = (name) => (handler) => window.__TAURI__.event.listen(name, (event) => handler(event.payload));
export const onEngine = on("engine");
export const onUpdate = on("update");

// Los selectores abiertos a la vez comparten la consulta al mismo servidor.
const pendingModels = new Map();
function localModels(url) {
  const key = url || null;
  if (!pendingModels.has(key)) {
    const request = invoke("local_models", { url: key }).finally(() => pendingModels.delete(key));
    pendingModels.set(key, request);
  }
  return pendingModels.get(key);
}

export const api = {
  start: () => invoke("start"),
  speak: (language) => invoke("speak", { language }),
  locateTools: () => invoke("locate_tools"),
  detectTools: () => invoke("detect_tools"),
  askModels: () => invoke("ask_models"),
  saveSettings: (settings) => invoke("save_settings", { settings }),
  openProject: (path, title) => invoke("open_project", { path, title }),
  relocate: (from, title) => invoke("relocate", { from, title }),
  rename: (id, title) => invoke("rename", { id, title }),
  notify: (title, body, show) => invoke("notify", { title, body, show }),
  job: (id) => invoke("job", { id }),
  localModels,
  send: (project, job, agents, split, text) => invoke("send", { project, job, agents, split, text }),
  startPlan: (id, tasks) => invoke("start_plan", { id, tasks }),
  useAll: (id) => invoke("use_all", { id }),
  dropPlan: (id) => invoke("drop_plan", { id }),
  stop: (id, agent = null) => invoke("stop", { id, agent }),
  review: (id, author, reviewer) => invoke("review", { id, author, reviewer }),
  fix: (id, entry) => invoke("fix", { id, entry }),
  resolve: (id, agent) => invoke("resolve", { id, agent }),
  retry: (id, agent, to = null) => invoke("retry", { id, agent, to }),
  diff: (id, agent, entry = null) => invoke("diff", { id, agent, entry }),
  trial: (id, agents) => invoke("trial", { id, agents }),
  deliver: (id, stamp) => invoke("deliver", { id, stamp }),
  check: (id, stamp, command, baseline, shared) => invoke("check", { id, stamp, command, baseline, shared }),
  stopCheck: (id) => invoke("stop_check", { id }),
  reviewDiff: (id, entry) => invoke("review_diff", { id, entry }),
  handoff: (id, agent, to) => invoke("handoff", { id, agent, to }),
  cancelStages: (id) => invoke("cancel_stages", { id }),
  apply: (id, agent) => invoke("apply", { id, agent }),
  undo: (id, entry) => invoke("undo", { id, entry }),
  discard: (id, agent) => invoke("discard", { id, agent }),
  remove: (id) => invoke("remove", { id }),
  openLink: (url) => invoke("open_link", { url }),
  openFolder: (id, agent) => invoke("open_folder", { id, agent }),
  findUpdate: () => invoke("find_update"),
  installUpdate: (stop) => invoke("install_update", { stop }),
  cancelUpdate: () => invoke("cancel_update"),
};
