import { html } from "./vendor/preact.js";
import { Icon } from "./icons.js";
import { t } from "./i18n.js";
import { NAME, SETUP, effortName, isLevel } from "./text.js";

const same = (a, b) => a.trim().toLowerCase() === b.trim().toLowerCase();

/** Con cuál trabaja si se le pide esto, que puede estar escrito a mano o no saberse nada de él. */
function find({ own, list }, { model: id, effort }) {
  if (!id) return own;
  const unknown = { id, name: id, effort: null, efforts: effort ? [effort] : [] };
  return list.find((one) => same(one.id, id) || same(one.name, id)) ?? unknown;
}

/** Con qué modelo trabaja una IA y cuánto razona. Se cambia ahí mismo, y vale desde el próximo mensaje. */
export function Model({ agent, models, chosen, disabled, onChange }) {
  const { own, list } = models;
  const model = find(models, chosen);
  // Al arrancar puede que aún no se sepa nada.
  if (!model && !list.length) return null;
  const supports = (one, effort) => one?.efforts.includes(effort);
  const picked = supports(model, chosen.effort) ? chosen.effort : null;
  const effort = picked ?? model?.effort;
  const pickModel = (id) =>
    onChange({ model: id, effort: supports(find(models, { model: id }), chosen.effort) ? chosen.effort : null });
  const its = t`El de ${SETUP[agent].program}`;
  const when = disabled ? t`Se puede cambiar cuando acabe.` : t`Si lo cambias, vale desde el próximo mensaje.`;
  return html`
    <span class="model">
      <${Pick} label=${t`Modelo`} of=${agent} title=${`${model ? t`Modelo: ${model.name}. ` : ""}${when}`} value=${chosen.model ? model.id : ""} disabled=${disabled} onPick=${pickModel}
        shown=${model?.name ?? t`Modelo`}>
        <option value="">${own ? `${its} (${own.name})` : its}</option>
        ${list.map((one) => html`<option value=${one.id}>${one.name}</option>`)}
        ${chosen.model && !list.includes(model) && html`<option value=${model.id}>${model.name}</option>`}
      <//>
      ${effort &&
      html`<${Pick} label=${t`Razonamiento`} of=${agent} title=${t`Razonamiento: ${effortName(effort)}. ${when}`} value=${picked ?? ""}
        disabled=${disabled || !model.efforts.length} onPick=${(effort) => onChange({ model: chosen.model, effort })}
        shown=${html`${isLevel(effort) && html`<span class="word">${t`razonamiento`} </span>`}${effortName(effort)}`}>
        <option value="">${model.effort ? t`Por defecto (${effortName(model.effort)})` : t`Por defecto`}</option>
        ${model.efforts.map((one) => html`<option value=${one}>${effortName(one)}</option>`)}
      <//>`}
    </span>
  `;
}

// Al usarlo con el ratón no se recuadra, y lo que se teclee después es el mensaje:
// si el teclado se quedara aquí, esas letras elegirían otro modelo.
const onPointerDown = (e) => (e.target.dataset.mouse = "");
const onKeyUp = (e) => e.key === "Tab" && delete e.target.dataset.mouse;
const backToMessage = (e) => "mouse" in e.target.dataset && document.querySelector(".composer textarea")?.focus();
const onKeyDown = (e) => e.key.length === 1 && backToMessage(e);

/** Un desplegable que, cerrado, solo enseña lo elegido. */
const Pick = ({ label, of, title, shown, value, disabled, onPick, children }) => html`
  <label class="pick" title=${title}>
    <span class="label">${label}</span>
    <span class="shown" aria-hidden="true">${shown}</span>
    ${!disabled && Icon.down}
    <select aria-label=${t`${label} de ${NAME[of]}`} value=${value} disabled=${disabled}
      onChange=${(e) => (onPick(e.target.value || null), backToMessage(e))}
      onPointerDown=${onPointerDown} onKeyDown=${onKeyDown} onKeyUp=${onKeyUp}>
      ${children}
    </select>
  </label>
`;
