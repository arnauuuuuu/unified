// Textos que dependen de los datos.
export const AGENTS = ["claude", "gpt"];
export const NAME = { claude: "Claude", gpt: "GPT" };
export const other = (agent) => (agent === "claude" ? "gpt" : "claude");

export const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;

const relative = new Intl.RelativeTimeFormat("es", { numeric: "auto", style: "short" });

export function ago(ms) {
  const minutes = Math.round((Date.now() - ms) / 60000);
  if (minutes < 1) return "ahora mismo";
  if (minutes < 60) return relative.format(-minutes, "minute");
  if (minutes < 60 * 24) return relative.format(-Math.round(minutes / 60), "hour");
  if (minutes < 60 * 24 * 7) return relative.format(-Math.round(minutes / 60 / 24), "day");
  return new Date(ms).toLocaleDateString("es", { day: "numeric", month: "short", year: "numeric" });
}

export function clock(ms) {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const [h, m, s] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60];
  const pad = (n) => String(n).padStart(2, "0");
  return h ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

/** Qué está haciendo una IA en un encargo, en dos o tres palabras. */
export function statusText(info, agent) {
  const [lane, peer] = [info[agent], info[other(agent)]];
  if (lane.status === "working") {
    const doing = {
      plan: "Preparando el reparto",
      review: `Revisando a ${NAME[other(agent)]}`,
      fix: "Corrigiendo",
      resolve: "Resolviendo el choque",
    };
    return doing[lane.order?.type] ?? "Trabajando";
  }
  if (info.plan) return "Espera tu visto bueno";
  if (peer.status === "working" && peer.order?.type === "plan") return "Esperando el reparto";
  if (beingReviewed(info, agent)) return `${NAME[other(agent)]} revisa su trabajo`;
  if (lane.status === "done") return "Ha terminado";
  if (lane.status === "failed") return lane.failure?.kind === "stopped" ? "Parado" : "No ha podido acabar";
  return "Sin tareas";
}

/** Lo que conviene saber de un encargo sin abrirlo. */
export function jobState(job) {
  const some = (test) => AGENTS.some((agent) => test(job[agent]));
  if (some((lane) => lane.status === "working")) return "Trabajando";
  if (job.plan) return "Espera tu visto bueno";
  if (some((lane) => lane.changes.length)) return "Hay cambios sin pasar";
  if (some((lane) => lane.status === "failed")) return "Se quedó a medias";
  return ago(Number(job.id));
}

export function beingReviewed(info, agent) {
  const peer = info[other(agent)];
  return peer.status === "working" && peer.order?.type === "review";
}

const DOING = {
  read: "Leyendo",
  edit: "Editando",
  command: "Ejecutando",
  search: "Buscando",
  web: "Consultando",
  other: "Usando",
};
export const doing = (action) => `${DOING[action.kind]} ${action.label.split("\n")[0]}`;

const COUNT = {
  read: ["lectura", "lecturas"],
  edit: ["edición", "ediciones"],
  command: ["comando", "comandos"],
  search: ["búsqueda", "búsquedas"],
  web: ["consulta web", "consultas web"],
  other: ["acción más", "acciones más"],
};

/** "3 lecturas, 2 ediciones, 1 comando" */
export function summary(actions) {
  const count = (test) => actions.filter(test).length;
  const parts = Object.entries(COUNT)
    .map(([kind, words]) => [count((a) => a.kind === kind), words])
    .filter(([n]) => n)
    .map(([n, words]) => plural(n, ...words));
  return parts.join(", ");
}

export const FAILURE = {
  not_installed: (agent) => `Falta instalar el programa de ${NAME[agent]}.`,
  logged_out: (agent) => `${NAME[agent]} no tiene la sesión iniciada.`,
  usage_limit: (agent) => `A ${NAME[agent]} no le queda uso por ahora.`,
  outdated: (agent) => `Hay que actualizar el programa de ${NAME[agent]}.`,
  other: (agent) => `${NAME[agent]} no ha podido acabar.`,
};

const windows = navigator.userAgent.includes("Windows");
export const TERMINAL = windows ? "PowerShell" : "una terminal";

/** Cómo instalar cada programa, según su documentación oficial. */
export const SETUP = {
  claude: {
    program: "Claude Code",
    install: windows ? "irm https://claude.ai/install.ps1 | iex" : "curl -fsSL https://claude.ai/install.sh | bash",
    login: "auth login",
    account: "tu cuenta de Claude, que tiene que ser de pago",
    docs: "https://code.claude.com/docs/en/setup",
  },
  gpt: {
    program: "Codex",
    install: windows
      ? 'powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 | iex"'
      : "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
    login: "login",
    account: "tu cuenta de ChatGPT",
    docs: "https://learn.chatgpt.com/docs/codex/cli",
  },
};

/** Con la ruta entera: la terminal no siempre encuentra por su nombre lo recién instalado. */
export function loginCommand(agent, program) {
  const quoted = windows ? `& "${program}"` : /[^\w@%+:,./-]/.test(program) ? `'${program}'` : program;
  return `${quoted} ${SETUP[agent].login}`;
}
