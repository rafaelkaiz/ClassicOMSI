import { html, useState } from '../vendor/preact-htm.js';
import { t } from './i18n.js';
import { useStore, remember, remembered } from './store.js';
import { Button, Dialog } from './ui.js';
import { saveSettings } from './data.js';
import { inTauri } from './api.js';

const ASKED = 'discord-asked';

export const asksDiscord = (s, asked) =>
  !asked && !s.boot?.first_start && !s.firstQuestions && !!s.ready && !!s.settings && s.settings.discord_status !== true && s.page !== 'setup' && !s.boot?.selftest && !s.changelog;

/** Asked once, on the first start: whether Discord shows ClassicOMSI as what you play. */
export function DiscordAsk() {
  const s = useStore();
  const [asked, setAsked] = useState(remembered(ASKED, '') === '1');
  if (!inTauri || !asksDiscord(s, asked || remembered(ASKED, '') === '1')) return null;
  const answer = (on) => {
    remember(ASKED, '1');
    setAsked(true);
    if (on) saveSettings({ discord_status: true });
  };
  const footer = html`<${Button} kind="ghost" label="Not now" onClick=${() => answer(false)} />
    <${Button} kind="primary" label="Yes, show it" onClick=${() => answer(true)} />`;
  return html`<${Dialog} title="Show ClassicOMSI in Discord?" onClose=${() => answer(false)} footer=${footer}>
    <p>${t('While you play, your Discord status can show ClassicOMSI with your map, bus and line. You can change this at any time in the settings.')}</p>
  </${Dialog}>`;
}
