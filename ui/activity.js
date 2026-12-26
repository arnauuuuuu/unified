import { t } from "./i18n.js";

// Cada entrada tiene hora de inicio. Al terminar una acción el motor sustituye su
// contenido, sin guardar una segunda hora. Los tramos indican el último evento.
const labels = {
  request: t`Petición`,
  tasks: t`Reparto`,
  message: t`Mensaje`,
  notice: t`Aviso`,
  review: t`Revisión`,
  applied: t`Aplicado`,
  failure: t`Error`,
  read: t`Leer`,
  edit: t`Editar`,
  search: t`Buscar`,
  command: t`Ejecutar`,
  web: t`Web`,
  other: t`Acción`,
};

export function describe(entry) {
  return labels[entry.type === "action" ? entry.kind : entry.type] ?? t`Actividad`;
}

export function historyOf(entries, agents) {
  const events = Object.values(entries).sort((a, b) => a.at - b.at || a.id - b.id);
  const rows = agents.map((agent) => {
    const own = events.filter((e) =>
      e.lane ? e.lane === agent : e.to?.includes(agent) || e.tasks?.some((t) => t.agent === agent),
    );
    return { agent, own };
  });
  return { rows, start: events[0]?.at, last: events.at(-1)?.at };
}

/** A partir de aquí, un rato sin nada se acorta. */
const PAUSE = 5 * 60000;

// En un encargo retomado al día siguiente, la noche ocuparía casi toda la línea. Los ratos largos
// sin nada se encogen: `at` da el sitio de un instante, y `time`, el instante de un sitio.
export function scaleOf(rows, start, end) {
  const times = [start, ...rows.flatMap(({ own }) => own.map((e) => e.at)), end]
    .filter((t) => t >= start && t <= end)
    .sort((a, b) => a - b);
  const gaps = times.slice(1).map((t, i) => t - times[i]);
  const active = gaps.reduce((sum, gap) => sum + (gap > PAUSE ? 0 : gap), 0);
  const short = Math.min(PAUSE, Math.max(1000, active * 0.06));
  const places = [0];
  for (const gap of gaps) places.push(places.at(-1) + (gap > PAUSE ? short : gap));
  const convert = (from, to) => (value) => {
    let [low, high] = [0, from.length - 1];
    while (high - low > 1) {
      const middle = (low + high) >> 1;
      if (from[middle] <= value) low = middle;
      else high = middle;
    }
    const width = from[high] - from[low];
    return to[low] + (width ? ((value - from[low]) * (to[high] - to[low])) / width : 0);
  };
  return { length: places.at(-1), at: convert(times, places), time: convert(places, times) };
}

// Mantener acotado el número de botones aunque el encargo tenga miles de eventos.
// En cada intervalo corto se muestra la última acción, sin perder el registro original.
export function segments(events, start, end, place = (t) => t) {
  const least = (place(end) - place(start)) / 80;
  const result = [];
  for (const e of events) {
    const label = describe(e);
    const previous = result.at(-1);
    if (previous?.label === label) continue;
    if (previous && place(e.at) - place(previous.at) < least) {
      previous.label = label;
      previous.event = e;
    } else {
      result.push({ at: e.at, label, event: e });
    }
  }
  return result.map((item, index) => ({ ...item, until: result[index + 1]?.at ?? end }));
}

export function snapshot(rows, at) {
  const counts = { read: [], edit: [], command: [] };
  const last = {};
  for (const { agent, own } of rows) {
    for (const e of own) {
      if (e.at > at) break;
      last[agent] = e;
      if (e.type === "action" && Object.hasOwn(counts, e.kind)) counts[e.kind].push(e.at);
    }
  }
  return { counts, last };
}
