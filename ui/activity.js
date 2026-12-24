// Cada entrada tiene hora de inicio. Al terminar una acción el motor sustituye su
// contenido, sin guardar una segunda hora. Los tramos indican el último evento.
const labels = {
  request: "Petición",
  tasks: "Reparto",
  message: "Mensaje",
  notice: "Aviso",
  review: "Revisión",
  applied: "Aplicado",
  failure: "Error",
  read: "Leer",
  edit: "Editar",
  search: "Buscar",
  command: "Ejecutar",
  web: "Web",
  other: "Acción",
};

export function describe(entry) {
  return labels[entry.type === "action" ? entry.kind : entry.type] ?? "Actividad";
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

// Mantener acotado el número de botones aunque el encargo tenga miles de eventos.
// En cada intervalo corto se muestra la última acción, sin perder el registro original.
export function segments(events, start, end) {
  const result = [];
  for (const e of events) {
    const label = describe(e);
    const previous = result.at(-1);
    if (previous?.label === label) continue;
    if (previous && e.at - previous.at < (end - start) / 80) {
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
