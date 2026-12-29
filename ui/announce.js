import { api } from "./api.js";
import { t } from "./i18n.js";
import { AGENTS, names } from "./text.js";

/** Lo último que se sabe de cada encargo que está en marcha. */
const working = new Map();
/** Entre una etapa y la siguiente hay un momento en el que no trabaja nadie. */
const REST = 1200;

/** Avisa cuando un encargo se queda parado: porque ha acabado, porque espera al usuario o porque ha fallado. */
export function announce(job) {
  const active = AGENTS.some((agent) => job[agent]?.status === "working");
  const before = working.has(job.id);
  if (active || before) working.set(job.id, active);
  if (active || !before) return;
  setTimeout(() => {
    if (working.get(job.id) !== false) return;
    working.delete(job.id);
    const body = outcome(job);
    if (body) api.notify(job.title, body, localStorage.getItem("avisar") !== "no").catch(() => {});
  }, REST);
}

export function outcome(job) {
  if (job.plan) return t`El reparto espera tu visto bueno.`;
  const failed = AGENTS.filter((agent) => job[agent]?.status === "failed");
  // Si lo ha parado el usuario, ya lo sabe.
  const broken = failed.filter((agent) => job[agent].failure?.kind !== "stopped");
  if (broken.length) return broken.length > 1 ? t`${names(broken)} no han podido acabar.` : t`${names(broken)} no ha podido acabar.`;
  if (failed.length || job.pipeline) return null;
  const done = AGENTS.filter((agent) => job[agent]?.status === "done");
  return done.length > 1 ? t`${names(done)} han terminado.` : t`${names(done)} ha terminado.`;
}
