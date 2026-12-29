// Textos que dependen de los datos.
export const NAME = { claude: "Claude", gpt: "GPT", gemini: "Gemini", grok: "Grok", kimi: "Kimi", mistral: "Mistral", local1: "Local 1", local2: "Local 2" };
export const AGENTS = Object.keys(NAME);
export function registerLocals(source) {
  for (const key of Object.keys(source ?? {})) {
    if (!/^local[1-9]\d*$/.test(key) || NAME[key]) continue;
    NAME[key] = "Local " + key.slice(5);
    SETUP[key] = SETUP.local1;
    AGENTS.push(key);
  }
}
export const EMPTY_LANE = { status: "idle", changes: [], since: 0 };

const NUMBER = ["ninguna", "una", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho"];
export const number = (n) => NUMBER[n] ?? String(n);

const list = new Intl.ListFormat("es");
/** "GPT", "GPT y Grok", "GPT, Grok y Kimi" */
export const names = (agents) => list.format(agents.map((agent) => NAME[agent]));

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
  const lane = info[agent] ?? EMPTY_LANE;
  const stage = info.pipeline?.tasks.find((task) => task.agent === agent)?.stage;
  if (stage > info.pipeline?.current) return stage === 7 ? "Espera la revisión final" : "Espera la etapa " + stage;
  if (lane.status === "working") {
    if (lane.order?.mine?.[0]?.stage === 7) return "Revisando el conjunto";
    const doing = {
      plan: "Preparando el reparto",
      review: `Revisando a ${NAME[lane.order?.author]}`,
      fix: "Corrigiendo",
      resolve: "Resolviendo el choque",
    };
    return doing[lane.order?.type] ?? "Trabajando";
  }
  const reviewing = reviewers(info, agent);
  if (info.plan?.team.includes(agent)) return "Espera tu visto bueno";
  if (planner(info)?.team.includes(agent)) return "Esperando el reparto";
  if (reviewing.length) return `${names(reviewing)} ${reviewing.length > 1 ? "revisan" : "revisa"} su trabajo`;
  if (lane.status === "done") return "Ha terminado";
  if (lane.status === "failed") return lane.failure?.kind === "stopped" ? "Parado" : "No ha podido acabar";
  return "Sin tareas";
}

/** Lo que conviene saber de un encargo sin abrirlo. */
export function jobState(job) {
  const some = (test) => AGENTS.some((agent) => test(job[agent] ?? EMPTY_LANE));
  if (some((lane) => lane.status === "working")) return "Trabajando";
  if (job.plan) return "Espera tu visto bueno";
  if (some((lane) => lane.changes.length)) return "Hay cambios sin pasar";
  if (some((lane) => lane.status === "failed")) return "Se quedó a medias";
  return ago(Number(job.id));
}

const doingNow = (info, type) =>
  AGENTS.filter((agent) => info[agent]?.status === "working" && info[agent].order?.type === type);

/** Lo que se le ha pedido a quien está preparando el reparto, si hay alguien. */
const planner = (info) => info[doingNow(info, "plan")[0]]?.order;

/** Quiénes están revisando lo que ha hecho `agent`. Mientras, no se puede tocar. */
export const reviewers = (info, agent) =>
  doingNow(info, "review").filter((reviewer) => info[reviewer].order.author === agent);

export const isWorking = (info, agent) => info[agent]?.status === "working";
export const isLocked = (info, agent) => isWorking(info, agent) || reviewers(info, agent).length > 0;

/** Con una o dos en Ajustes, el usuario no elige carriles: se ven siempre. */
export const isMany = (team) => team.length > 2;

/** Las que han tenido algo que hacer en un encargo, o están a la espera del reparto. */
export function involved(info) {
  const waiting = info.pipeline?.tasks.map((t) => t.agent) ?? info.plan?.team ?? planner(info)?.team ?? [];
  return AGENTS.filter((agent) => {
    const { status, order, report, changes } = info[agent] ?? EMPTY_LANE;
    // Quien solo ha hecho el reparto no cuenta.
    const planned = order?.type === "plan" && status === "done";
    return waiting.includes(agent) || report || changes.length || (order && !planned);
  });
}

/** Los carriles que hay que enseñar de un encargo. */
export function lanesOf(info, team) {
  const own = involved(info);
  if (!isMany(team)) return AGENTS.filter((agent) => own.includes(agent) || team.includes(agent));
  return own.length ? own : AGENTS.filter((agent) => (info[agent] ?? EMPTY_LANE).status !== "idle");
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

/** Los que son solo sí o no se explican sin decir «razonamiento» delante. */
const SWITCH = { off: "sin razonar", none: "sin razonar", on: "razonando" };
const EFFORT = {
  minimal: "mínimo",
  low: "bajo",
  medium: "medio",
  high: "alto",
  xhigh: "muy alto",
  max: "máximo",
  persistent: "persistente",
};
/** Cuánto razona, como lo llama su programa y dicho en español. */
export const effortName = (effort) => SWITCH[effort] ?? EFFORT[effort] ?? effort;
export const isLevel = (effort) => !SWITCH[effort];

const windows = navigator.userAgent.includes("Windows");
export const TERMINAL = windows ? "PowerShell" : "la terminal";
/** Al actualizar: en Windows se instala solo para el usuario, y no hace falta. */
export const ASKS_PASSWORD = !windows;
export const OPEN_TERMINAL = windows
  ? "Abre PowerShell: pulsa la tecla de Windows, escribe «powershell» y pulsa Intro."
  : navigator.userAgent.includes("Mac")
    ? "Abre la terminal: pulsa ⌘ y espacio, escribe «terminal» y pulsa Intro."
    : "Abre la terminal: pulsa la tecla de Windows, escribe «terminal» y pulsa Intro.";

const BROWSER = "Se abre el navegador: entra con tu cuenta y acepta.";

/** Cómo se instala cada programa y qué pregunta al entrar, según su documentación y él mismo. */
export const SETUP = {
  local1: { program: "servidor local" },
  local2: { program: "servidor local" },
  claude: {
    program: "Claude Code",
    install: windows ? "irm https://claude.ai/install.ps1 | iex" : "curl -fsSL https://claude.ai/install.sh | bash",
    login: "auth login",
    account: "tu cuenta de Claude, que tiene que ser de pago",
    enter: BROWSER,
    docs: "https://code.claude.com/docs/en/setup",
  },
  gpt: {
    program: "Codex",
    install: windows
      ? 'powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 | iex"'
      : "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
    login: "login",
    account: "tu cuenta de ChatGPT",
    enter: BROWSER,
    docs: "https://learn.chatgpt.com/docs/codex/cli",
  },
  gemini: {
    program: "Antigravity CLI",
    install: windows
      ? "irm https://antigravity.google/cli/install.ps1 | iex"
      : "curl -fsSL https://antigravity.google/cli/install.sh | bash",
    login: "login",
    account: "tu cuenta de Google",
    enter: BROWSER,
    docs: "https://antigravity.google/docs/cli",
    guard:
      "Solo ejecuta comandos si su programa te ofrece el modo automático (en Windows, con el 11 al día). En ese modo puede tocar por su cuenta cosas de fuera de su copia que considere seguras.",
  },
  grok: {
    program: "Grok Build",
    install: windows ? "irm https://x.ai/cli/unified/install.ps1 | iex" : "curl -fsSL https://x.ai/cli/unified/install.sh | bash",
    login: "login",
    account: "tu cuenta de Grok",
    enter:
      "Te pregunta cómo quieres entrar. Baja con la flecha hasta «Sign in with Grok» y pulsa Intro: la opción que viene marcada no usa tu plan de Grok. Después se abre el navegador: entra con tu cuenta y acepta.",
    docs: "https://docs.x.ai/build/overview",
    guard: "Unified no le deja escribir archivos fuera de su copia. Los comandos los revisa su propio programa.",
  },
  kimi: {
    program: "Kimi Code",
    install: windows
      ? "irm https://code.kimi.ai/kimi-code/install.ps1 | iex"
      : "curl -fsSL https://code.kimi.ai/kimi-code/install.sh | bash",
    login: "login",
    account: "tu cuenta de Kimi, con el plan Plus o uno superior",
    enter: `${BROWSER} Si no se abre, copia en él el enlace que sale en ${TERMINAL}.`,
    docs: "https://www.kimi.com/code/docs/en/",
    guard:
      "Unified no le deja escribir archivos fuera de su copia, pero nadie revisa los comandos que ejecuta: solo se paran los que su programa da por peligrosos.",
  },
  mistral: {
    program: "Mistral Vibe",
    install: windows
      ? 'powershell -ExecutionPolicy ByPass -c "irm https://astral.sh/uv/install.ps1 | iex"; & "$HOME\\.local\\bin\\uv.exe" tool install --python 3.14 mistral-vibe'
      : "curl -LsSf https://mistral.ai/vibe/install.sh | bash",
    login: "--setup",
    account: "tu cuenta de Mistral",
    enter:
      "Pulsa Intro en cada pregunta: vale lo que viene marcado. Al final se abre el navegador o te da un enlace, que se copia con la tecla C: ábrelo, entra con tu cuenta y acepta.",
    docs: "https://docs.mistral.ai/vibe/code/cli",
    guard: "Todo lo que hace lo revisa su propio programa, también si quiere escribir fuera de su copia.",
  },
};

/** Lo que pide OpenAI para que Ubuntu 24.04 deje a GPT crear su zona protegida. */
export const UNBLOCK = {
  command:
    "sudo apt update && sudo apt install -y bubblewrap apparmor-profiles apparmor-utils && sudo install -m 0644 /usr/share/apparmor/extra-profiles/bwrap-userns-restrict /etc/apparmor.d/bwrap-userns-restrict && sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict",
  docs: "https://learn.chatgpt.com/docs/sandboxing",
};

/** Con la ruta entera: la terminal no siempre encuentra por su nombre lo recién instalado. */
export function loginCommand(agent, program) {
  const quoted = windows ? `& "${program}"` : /[^\w@%+:,./-]/.test(program) ? `'${program}'` : program;
  return `${quoted} ${SETUP[agent].login}`;
}
