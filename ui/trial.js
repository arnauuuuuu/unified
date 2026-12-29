import { html, useEffect, useState } from "./vendor/preact.js";
import { api } from "./api.js";
import { Dialog, File } from "./dialogs.js";
import { say, t } from "./i18n.js";
import { Mark } from "./icons.js";
import { NAME, names, plural } from "./text.js";

const checkKey = (tree, command, shared) => JSON.stringify([tree, command.trim(), shared]);

function Branches({ agents, picked }) {
  return html`<svg class="branches" aria-hidden="true" viewBox="0 0 1000 36" preserveAspectRatio="none">
    ${agents.map((agent, index) => {
      const x = ((index + 0.5) * 1000) / agents.length;
      return html`<path class=${picked.includes(agent) ? agent : "off"} d=${"M" + x + " 0 C" + x + " 30 500 6 500 36"} />`;
    })}
  </svg>`;
}

/** Las combinaciones se calculan bajo demanda. Solo se conserva el resumen. */
function History({ agents, history, checks, command, shared, choose }) {
  const keys = new Set([...Object.keys(history), agents.join(" "), ...agents]);
  if (agents.length > 2) {
    for (const agent of agents) keys.add(agents.filter((a) => a !== agent).join(" "));
  }
  return html`<div class="history">
    <p>${t`Elige una combinación para ensayarla de nuevo. Los resultados anteriores corresponden al último ensayo de cada selección.`}</p>
    ${[...keys].map((key) => {
      const row = history[key];
      const members = key.split(" ");
      const check = row && checks[checkKey(row.tree, command, shared)];
      return html`<button onClick=${() => choose(members)}>
        <${Mark} lanes=${members.map((a) => [a])} joined=${row && !row.conflict} />
        <strong>${names(members)}</strong>
        <span class=${row?.conflict ? "removed" : ""}>${!row ? t`Sin ensayar` : row.conflict ? t`Conflicto` : plural(row.count, t`archivo`, t`archivos`)}</span>
        <span class=${!row || row.conflict || !check ? "" : check.passed ? "added" : "removed"}>
          ${!row || row.conflict ? "—" : !check ? t`Sin probar` : check.passed ? t`Prueba superada` : t`Prueba fallida`}
        </span>
      </button>`;
    })}
  </div>`;
}

/** La selección se compara con el proyecto actual, también si se elige una sola IA. */
export function Trial({ info, agents, onDone, onClose }) {
  const { id } = info;
  const [picked, setPicked] = useState(agents);
  const [version, refresh] = useState(0);
  const [result, setResult] = useState();
  const [error, setError] = useState();
  const [busy, setBusy] = useState();
  const [view, setView] = useState("joint");
  const [command, setCommand] = useState("");
  const [shared, setShared] = useState(true);
  const [checks, setChecks] = useState({});
  const [history, setHistory] = useState({});
  const [diffs, setDiffs] = useState({});
  const key = picked.join(" ") + "/" + version;
  const current = result?.key === key ? result.data : null;
  const conflicts = current?.conflicts ?? [];
  const clean = current && !conflicts.length;
  const tests = (baseline) => checkKey(baseline ? current?.stamp.project : current?.stamp.result, command, shared);
  const checked = checks[tests(false)];

  useEffect(() => {
    let active = true;
    setError(null);
    api.trial(id, picked).then((data) => {
      if (!active) return;
      setResult({ key, data });
      const row = { count: data.files.length, tree: data.stamp.result, conflict: !!data.conflicts.length };
      setHistory((old) => ({ ...old, [picked.join(" ")]: row }));
      setView(data.conflicts.length ? "compare" : "joint");
    }, (e) => active && setError(say(String(e))));
    return () => (active = false);
  }, [key]);

  useEffect(() => {
    if (view !== "compare" || !current) return;
    let active = true;
    setDiffs({});
    for (const agent of picked) {
      api.diff(id, agent).then(
        (files) => active && setDiffs((old) => ({ ...old, [agent]: files })),
        (e) => active && setError(say(String(e))),
      );
    }
    return () => (active = false);
  }, [view, current]);

  const toggle = (agent) => setPicked(agents.filter((a) => picked.includes(a) !== (a === agent)));
  const run = async (what, work) => {
    if (busy) return;
    setBusy(what);
    setError(null);
    try {
      await work();
    } catch (problem) {
      setError(say(String(problem)));
    } finally {
      setBusy(null);
    }
  };
  const test = (baseline) => run("test", async () => {
    setChecks((old) => ({ ...old, [tests(baseline)]: null }));
    const report = await api.check(id, current.stamp, command.trim(), baseline, shared);
    setChecks((old) => ({ ...old, [tests(baseline)]: report }));
  });
  const deliver = () => run("delivery", async () => {
    await api.deliver(id, current.stamp);
    onDone(picked);
  });
  const actions = html`
    <button disabled=${busy} onClick=${() => refresh(version + 1)}>${t`Repetir ensayo`}</button>
    <button class="primary" disabled=${busy || !clean || !current.files.length} onClick=${deliver}>
      ${busy === "delivery" ? t`Pasando…` : t`Pasar a mi proyecto`}
    </button>`;
  return html`
    <${Dialog} title=${t`Ensayar la entrega`} wide locked=${!!busy} actions=${actions} onClose=${onClose}>
      <div class="trial">
        <div class="trial-pick">
          <div class="trial-options" role="group" aria-label=${t`Combinar propuestas`}>
            ${agents.map((agent) => html`<label class=${agent}>
              <input type="checkbox" checked=${picked.includes(agent)}
                disabled=${busy || (picked.length === 1 && picked.includes(agent))} onChange=${() => toggle(agent)} />
              <strong>${NAME[agent]}</strong>
              <span>${plural(info[agent].changes.length, t`archivo`, t`archivos`)}</span>
            </label>`)}
          </div>
          <${Branches} agents=${agents} picked=${picked} />
          <div class="trial-summary" role="status">
            <${Mark} lanes=${picked.map((a) => [a])} joined=${!!clean} />
            ${!current ? error ? t`Ensayo interrumpido` : t`Preparando la combinación…`
              : !clean ? html`<span class="removed">${t`Conflicto en ${conflicts.join(", ")}. Cambia la selección.`}</span>`
              : !current.files.length ? t`Ya está en tu proyecto.`
              : html`<span>${[plural(current.files.length, t`archivo`, t`archivos`), t`Sin conflictos`,
                !checked ? t`Sin probar` : checked.passed ? t`Prueba superada` : t`Prueba fallida`].join(" · ")}</span>`}
          </div>
        </div>
        ${error && html`<p class="notice removed" role="alert">${error}</p>`}
        <div class="trial-tabs">
          ${[["joint", t`Resultado conjunto`], ["compare", t`Por IA`], ["tests", t`Pruebas`], ["history", t`Combinaciones`]].map(([tab, text]) =>
            html`<button aria-pressed=${view === tab} disabled=${busy || (tab !== "history" && (!current || (tab !== "compare" && !clean)))}
              onClick=${() => setView(tab)}>${text}</button>`)}
          <span>${t`Sin cambios en tu proyecto`}</span>
        </div>
        ${view === "history" && html`<${History} ...${{ agents, history, checks, command, shared }}
          choose=${(members) => { setPicked(members); refresh(version + 1); }} />`}
        ${clean && view === "joint" && html`<div class="files" key=${key} tabindex="0">
          ${current.files.map((file) => html`<${File} ...${file} />`)}
        </div>`}
        ${current && view === "compare" && html`<div class="trial-columns">
          ${picked.map((agent) => html`<section class=${agent} key=${agent}>
            <h3>${NAME[agent]}</h3>
            <div class="files" tabindex="0">${diffs[agent]?.slice().sort((a, b) =>
              Number(conflicts.includes(b.path)) - Number(conflicts.includes(a.path))
            ).map((file) => html`<${File} ...${file} />`) ?? t`Cargando…`}</div>
          </section>`)}
        </div>`}
        ${clean && view === "tests" && html`<div class="trial-check">
          <label>${t`Comando de prueba`}
            <input spellcheck="false" disabled=${busy} value=${command} placeholder=${t`Por ejemplo, cargo test`}
              onInput=${(e) => setCommand(e.target.value)} />
          </label>
          <label class="inline">
            <input type="checkbox" disabled=${busy} checked=${shared} onChange=${(e) => setShared(e.target.checked)} />
            ${t`Usar las dependencias de tu proyecto (las carpetas que se comparten)`}
          </label>
          <p>${t`Programa y argumentos, sin intérprete de comandos. Hasta dos minutos por prueba. Cada ejecución usa una copia temporal sin los archivos que git ignora, como «.env». Se ejecuta con tus permisos.`}</p>
          ${busy === "test" ? html`<button onClick=${() => api.stopCheck(id)}>${t`Parar prueba`}</button>` :
            html`<div class="buttons">
              <button disabled=${busy || !command.trim()} onClick=${() => test(true)}>${t`Probar proyecto actual`}</button>
              <button disabled=${busy || !command.trim()} onClick=${() => test(false)}>${t`Probar ${names(picked)}`}</button>
            </div>`}
          ${[true, false].map((base) => {
            const report = checks[tests(base)];
            return report && html`<section>
              <h3>${base ? t`Proyecto actual` : names(picked)} · <span class=${report.passed ? "added" : "removed"}>
                ${report.passed ? t`Prueba superada` : t`Prueba fallida`}</span></h3>
              ${report.output && html`<pre>${report.output}</pre>`}
            </section>`;
          })}
        </div>`}
      </div>
    <//>`;
}
