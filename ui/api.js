// Órdenes al motor. Cada una es una función de `app/src/main.rs`.
const { invoke } = window.__TAURI__.core;

export const onEngine = (handler) => window.__TAURI__.event.listen("engine", (event) => handler(event.payload));

export const api = {
  start: () => invoke("start"),
  detectTools: () => invoke("detect_tools"),
  saveSettings: (settings) => invoke("save_settings", { settings }),
  openProject: (path = null) => invoke("open_project", { path }),
  job: (id) => invoke("job", { id }),
  send: (project, job, target, text) => invoke("send", { project, job, target, text }),
  startPlan: (id, tasks) => invoke("start_plan", { id, tasks }),
  dropPlan: (id) => invoke("drop_plan", { id }),
  stop: (id, agent = null) => invoke("stop", { id, agent }),
  review: (id, author) => invoke("review", { id, author }),
  fix: (id, reviewer) => invoke("fix", { id, reviewer }),
  resolve: (id, agent) => invoke("resolve", { id, agent }),
  retry: (id, agent, handOver) => invoke("retry", { id, agent, handOver }),
  diff: (id, agent, entry = null) => invoke("diff", { id, agent, entry }),
  apply: (id, agent) => invoke("apply", { id, agent }),
  undo: (id, entry) => invoke("undo", { id, entry }),
  discard: (id, agent) => invoke("discard", { id, agent }),
  remove: (id) => invoke("remove", { id }),
  openLink: (url) => invoke("open_link", { url }),
  openFolder: (id, agent) => invoke("open_folder", { id, agent }),
};
