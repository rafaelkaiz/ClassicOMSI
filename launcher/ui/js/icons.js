// The launcher's icons (see line-icons.js): thin lines in the text's colour with a part in
// the accent colour.

import { html } from '../vendor/preact-htm.js';
import { LINE_ICONS } from './line-icons.js';

export function Icon({ name, size }) {
  const s = size || 20;
  const [line, accent] = LINE_ICONS[name] || LINE_ICONS.info;
  return html`<svg class="icon" viewBox="0 0 24 24" width=${s} height=${s} fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d=${line} />${accent && html`<path class="accent" d=${accent} />`}</svg>`;
}
