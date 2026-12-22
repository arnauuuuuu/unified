import { html } from "./vendor/preact.js";

const icon = (path) => html`<svg class="icon" viewBox="0 0 16 16" aria-hidden="true"><path d=${path} /></svg>`;

export const Icon = {
  plus: icon("M8 3v10M3 8h10"),
  chevrons: icon("M5 6.5l3-3 3 3M5 9.5l3 3 3-3"),
  chevron: icon("M6 4l4 4-4 4"),
  sliders: icon("M2.5 5h6M11.5 5h2M10 3.5v3M2.5 11h2M7.5 11h6M6 9.5v3"),
  trash: icon("M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5"),
  stop: icon("M4.5 4.5h7v7h-7z"),
  close: icon("M4 4l8 8M12 4l-8 8"),
  right: icon("M3 8h10M9.5 4.5L13 8l-3.5 3.5"),
  left: icon("M13 8H3M6.5 4.5L3 8l3.5 3.5"),
};

/** La U de Unified: un carril por IA y el proyecto donde se juntan. */
export const Mark = ({ claude = "done", gpt = "done", joined = true, title }) => html`
  <svg class="mark" viewBox="0 0 24 24" role=${title ? "img" : null} aria-hidden=${title ? null : "true"}>
    ${title && html`<title>${title}</title>`}
    <path class="claude ${claude}" d="M5 4v7a7 7 0 0 0 7 7" />
    <path class="gpt ${gpt}" d="M19 4v7a7 7 0 0 1-7 7" />
    <circle class=${joined ? "joined" : ""} cx="12" cy="18" r="3.4" />
  </svg>
`;
