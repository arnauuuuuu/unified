import { html } from "./vendor/preact.js";

const icon = (path) => html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d=${path} /></svg>`;

export const Icon = {
  plus: icon("M8 3v10M3 8h10"),
  chevrons: icon("M5 6.5l3-3 3 3M5 9.5l3 3 3-3"),
  chevron: icon("M6 4l4 4-4 4"),
  down: icon("M4.5 6.5L8 10l3.5-3.5"),
  sliders: icon("M2.5 5h6M11.5 5h2M10 3.5v3M2.5 11h2M7.5 11h6M6 9.5v3"),
  trash: icon("M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5"),
  pencil: icon("M3 13l.7-2.8L10.8 3l2.2 2.2-7.2 7.1zM9.3 4.5l2.2 2.2"),
  stop: icon("M4.5 4.5h7v7h-7z"),
  close: icon("M4 4l8 8M12 4l-8 8"),
  right: icon("M3 8h10M9.5 4.5L13 8l-3.5 3.5"),
  download: icon("M8 3v7M4.8 7L8 10.2 11.2 7M3.5 13h9"),
  left: icon("M13 8H3M6.5 4.5L3 8l3.5 3.5"),
  expand: icon("M9.5 3H13v3.5M13 3L9 7M6.5 13H3V9.5M3 13l4-4"),
  shrink: icon("M12.5 6.5H9.5V3.5M9.5 6.5l4-4M3.5 9.5h3v3M6.5 9.5l-4 4"),
};

/** La U de Unified: un carril por IA y el proyecto donde se juntan. */
export function Mark({ lanes, joined = true, title }) {
  // Con más de dos, los carriles se reparten el ancho y van más finos.
  const [n, wide] = [lanes.length, 14 / Math.max(1, lanes.length - 1)];
  const path = (index) => {
    if (n === 1) return "M12 4v14";
    const x = 5 + index * wide;
    if (Math.abs(x - 12) < 0.1) return "M12 4v14";
    return x < 12 ? `M${x} 4v7a${12 - x} 7 0 0 0 ${12 - x} 7` : `M${x} 4v7a${x - 12} 7 0 0 1 ${12 - x} 7`;
  };
  return html`
    <svg class="mark" viewBox="0 0 24 24" role=${title ? "img" : null} aria-hidden=${title ? null : "true"}>
      ${title && html`<title>${title}</title>`}
      ${lanes.map(([agent, state = "done"], index) =>
        html`<path class="${agent} ${state}" d=${path(index)} stroke-width=${n > 4 ? 1.8 : n > 2 ? 2.4 : 3.2} />`)}
      <circle class=${joined ? "joined" : ""} cx="12" cy="18" r="3.4" />
    </svg>
  `;
}
