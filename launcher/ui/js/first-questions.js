import { html, useState, useEffect } from '../vendor/preact-htm.js';
import { t, setLanguage } from './i18n.js';
import { useStore, set, remember, remembered, toast } from './store.js';
import { Button, Dialog, Select } from './ui.js';
import { Icon } from './icons.js';
import { saveSettings } from './data.js';
import { call, inTauri } from './api.js';
import { modernOffered, TRAFFIC_PRESET_KEYS } from './pages/settings-schema.js';

const DONE = 'first-questions';

export const asksFirst = (s, done) =>
  !!s.ready && !!s.settings && !s.boot?.selftest && s.page !== 'setup' && (!!s.firstQuestions || (!done && !!s.boot?.first_start));

export function systemLanguage(languages, wanted) {
  const iso = String(wanted || '').toLowerCase();
  const base = iso.split('-')[0];
  const zh = base === 'zh' ? (/hant|tw|hk|mo/.test(iso) ? 'zh-tw' : 'zh') : null;
  const hit = [zh, iso, base === 'fil' ? 'tl' : base].map((x) => x && languages.find((l) => l.iso.toLowerCase() === x)).find(Boolean);
  return hit?.code || null;
}

export function advice(preset, threads) {
  const strong = ['High', 'Extra', 'Max', 'Ultra'].includes(preset);
  const picture = preset === 'Low' ? 0 : strong ? 2 : 1;
  const streets = threads > 0 && threads <= 4 ? 0 : threads > 0 && threads <= 8 ? Math.min(picture, 1) : picture;
  return { picture, streets, presets: ['Low', 'Medium', strong ? preset : 'High'] };
}

export function answers(presets, names, picture, streets, discord, modern) {
  const of = (i) => presets.find((p) => p.name === names[i])?.settings || {};
  const patch = { ...of(picture), discord_status: discord };
  if (picture === 2 && modern) Object.assign(patch, { graphics: 'modern', window_reflections: names[2] === 'High' ? 'low' : 'medium' });
  for (const k of TRAFFIC_PRESET_KEYS) if (k in of(streets)) patch[k] = of(streets)[k];
  return patch;
}

function Cards({ label, options, value, best, onChange }) {
  return html`<div class="question-cards" role="radiogroup" aria-label=${t(label)}>
    ${options.map(([icon, title, text, mode], i) => html`<button type="button" role="radio" aria-checked=${value === i} class=${'question-card' + (value === i ? ' on' : '')} onClick=${() => onChange(i)}>
      <${Icon} name=${icon} size=${30} /><b>${t(title)}</b>${mode && html`<span class="question-mode">${mode}</span>`}<span>${t(text)}</span>
      ${best === i && html`<span class="question-best">${t('Recommended for your PC')}</span>`}
    </button>`)}
  </div>`;
}

const LINKS = [['Discord', 'https://discord.gg/e45bqfCNen'], ['GitHub', 'https://github.com/rafaelkaiz/ClassicOMSI']];
const openUrl = (url) => call('open_url', { url }).catch((e) => toast(t(e.message), 'error'));

function Welcome({ languages, value, onChange }) {
  return html`<div class="question-welcome">
    <label class="question-language"><span>${t('Language')}</span><${Select} raw value=${value} options=${languages.map((l) => [l.code, l.name])} onChange=${onChange} /></label>
    <img class="wordmark on-dark" src="classicomsi-wordmark-light.svg" alt="" /><img class="wordmark on-light" src="classicomsi-wordmark-dark.svg" alt="" />
    <p>${t('Drive the buses and maps of your OMSI 2 with a new engine. Three short questions now set up ClassicOMSI for your PC.')}</p>
    <p class="muted">${t('If you need help or find a problem, you can reach us on Discord and GitHub.')}</p>
    <div class="row">${LINKS.map(([name, url]) => html`<${Button} icon="external" onClick=${() => openUrl(url)}>${name}</${Button}>`)}</div>
  </div>`;
}

const FOR = ['For modest PCs', 'For most PCs', 'For powerful PCs'];

function Questions() {
  const s = useStore();
  const [step, setStep] = useState(s.firstQuestions ? 0 : -1);
  const [fit, setFit] = useState(null);
  const [presets, setPresets] = useState(null);
  const [picture, setPicture] = useState(null);
  const [streets, setStreets] = useState(null);
  const [discord, setDiscord] = useState(s.settings.discord_status === true);
  const [busy, setBusy] = useState(false);
  const languages = s.boot?.languages || [];
  const [spoken, setSpoken] = useState(s.settings.language);
  const speak = async (code) => {
    setSpoken(code);
    await setLanguage(languages.find((l) => l.code === code)?.iso || 'en');
    set({});
  };
  useEffect(() => {
    const own = !s.firstQuestions && systemLanguage(languages, navigator.language);
    if (own && own !== spoken) speak(own);
  }, []);
  useEffect(() => {
    let gone = false;
    call('graphics_presets', {}).then((p) => !gone && setPresets(p)).catch(() => !gone && setPresets([]));
    call('graphics_recommended')
      .catch(() => ({ preset: 'Medium' }))
      .then((r) => !gone && setFit(advice(r.preset, navigator.hardwareConcurrency || 0)));
    return () => (gone = true);
  }, []);
  useEffect(() => {
    document.querySelector('.question-card.on')?.focus();
  }, [step, fit]);
  const modern = modernOffered(s.settings, s.boot?.platform);
  const best = fit || advice('Medium', 0);
  const chosen = [picture ?? best.picture, streets ?? best.streets];
  const close = () => {
    remember(DONE, '1');
    remember('discord-asked', '1');
    set({ firstQuestions: false, boot: { ...s.boot, first_start: false } });
  };
  const finish = async () => {
    setBusy(true);
    try {
      if (await saveSettings({ ...answers(presets || [], best.presets, chosen[0], chosen[1], discord, modern), language: spoken })) close();
    } catch (e) {
      toast(t(e.message), 'error');
    }
    setBusy(false);
  };
  const pages = [
    ['What do you prefer?', html`<${Cards} label="What do you prefer?" value=${chosen[0]} best=${fit?.picture} onChange=${setPicture}
      options=${[['play', 'Smooth driving', FOR[0], 'Classic'], ['bus', 'Balanced', FOR[1], 'Classic Plus'], ['star', 'Better looking', FOR[2], modern ? 'Modern' : 'Classic Plus']]} />`],
    ['How busy should the streets be?', html`<${Cards} label="How busy should the streets be?" value=${chosen[1]} best=${fit?.streets} onChange=${setStreets}
      options=${[['person', 'Quiet', FOR[0]], ['traffic', 'Normal', FOR[1]], ['users', 'Busy', FOR[2]]]} />`],
    ['Show in Discord what you drive?', html`<${Cards} label="Show in Discord what you drive?" value=${discord ? 0 : 1} onChange=${(i) => setDiscord(i === 0)}
      options=${[['check', 'Yes', 'Your friends see the map, the bus and the line'], ['x', 'No', 'Nobody sees anything']]} />`],
  ];
  const welcome = step < 0;
  const last = step === pages.length - 1;
  const footer = html`<span class="muted small question-step">${!welcome && `${step + 1} / ${pages.length}`}</span>
    ${step > 0 && html`<${Button} kind="ghost" label="Back" disabled=${busy} onClick=${() => setStep(step - 1)} />`}
    <${Button} kind="primary" big label=${welcome ? 'Continue' : last ? 'Done' : 'Next'} disabled=${busy || (!welcome && (!presets || !fit))} onClick=${() => (last ? finish() : setStep(step + 1))} />`;
  return html`<${Dialog} title=${welcome ? 'Welcome to ClassicOMSI' : pages[step][0]} modal class="questions" onClose=${s.firstQuestions ? close : finish} footer=${footer}>
    ${welcome ? html`<${Welcome} languages=${languages} value=${spoken} onChange=${speak} />` : html`${pages[step][1]}
    <p class="muted small question-later">${t('You can change this in the settings at any time.')}</p>`}
  </${Dialog}>`;
}

export function FirstQuestions() {
  const s = useStore();
  if (!inTauri || !asksFirst(s, remembered(DONE, '') === '1')) return null;
  return html`<${Questions} />`;
}
