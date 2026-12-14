// The launcher's icons (see flat-icons.js): flat shapes in the text's colour with a part in
// the accent colour.

import { html } from '../vendor/preact-htm.js';
import { ICONS } from './flat-icons.js';

export function Icon({ name, size }) {
  const s = size || 20;
  const [shape, accent] = ICONS[name] || ICONS.info;
  return html`<svg class="icon" viewBox="0 0 24 24" width=${s} height=${s} fill="currentColor" fill-rule="evenodd" aria-hidden="true"><path d=${shape} />${accent && html`<path class="accent" d=${accent} />`}</svg>`;
}
