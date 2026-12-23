import { html } from "./vendor/preact.js";
import { Icon } from "./icons.js";
import { NAME, SETUP, effortName } from "./text.js";

const same = (a, b) => a.trim().toLowerCase() === b.trim().toLowerCase();

/** El modelo con el que trabaja si se le pide `id`, que puede estar escrito a mano. Sin él, el suyo. */
function find({ own, list }, id) {
  if (!id) return own;
  return list.find((one) => same(one.id, id) || same(one.name, id)) ?? { id, name: id, effort: null, efforts: [] };
}

/** Con qué modelo trabaja una IA y cuánto razona. Se cambia ahí mismo, y vale desde el próximo mensaje. */
export function Model({ agent, models, chosen, disabled, onChange }) {
  const model = find(models, chosen.model);
  // Al arrancar puede que aún no se sepa.
  if (!model) return null;
  const { list, own } = models;
  const supports = (one, effort) => one?.efforts.includes(effort);
  const effort = supports(model, chosen.effort) ? chosen.effort : null;
  const pickModel = (id) => {
    const next = find(models, id);
    onChange({ model: id, effort: supports(next, chosen.effort) ? chosen.effort : null });
  };
  const its = `El de ${SETUP[agent].program}`;
  const known = !chosen.model || list.includes(model);
  return html`
    <span class="model">
      <${Pick} label="Modelo" of=${agent} shown=${model.name} value=${chosen.model ? model.id : ""} disabled=${disabled} onPick=${pickModel}>
        <option value="">${own ? `${its} (${own.name})` : its}</option>
        ${list.map((one) => html`<option value=${one.id}>${one.name}</option>`)}
        ${!known && html`<option value=${model.id}>${model.name}</option>`}
      <//>
      ${(effort ?? model.effort) &&
      html`<${Pick} label="Razonamiento" of=${agent} shown=${effortName(effort ?? model.effort)} value=${effort ?? ""}
        disabled=${disabled || model.efforts.length < 2} onPick=${(effort) => onChange({ model: chosen.model, effort })}>
        <option value="">Por defecto (${effortName(model.effort)})</option>
        ${model.efforts.map((one) => html`<option value=${one}>${effortName(one)}</option>`)}
      <//>`}
    </span>
  `;
}

/** Un desplegable que, cerrado, solo enseña lo elegido. */
const Pick = ({ label, of, shown, value, disabled, onPick, children }) => html`
  <label class="pick" title=${`${label}: ${shown}`}>
    <span class="label">${label}</span>
    <span class="shown" aria-hidden="true">${shown}</span>
    ${!disabled && Icon.down}
    <select aria-label=${`${label} de ${NAME[of]}`} value=${value} disabled=${disabled} onChange=${(e) => onPick(e.target.value || null)}>
      ${children}
    </select>
  </label>
`;
