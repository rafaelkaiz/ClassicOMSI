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

export function answers(presets, names, picture, streets, discord, modern, trafficKeys) {
  const of = (i) => presets.find((p) => p.name === names[i])?.settings || {};
  const patch = { ...of(picture), discord_status: discord };
  if (picture === 2 && modern) Object.assign(patch, { graphics: 'modern', window_reflections: names[2] === 'High' ? 'low' : 'medium' });
  for (const k of trafficKeys) if (k in of(streets)) patch[k] = of(streets)[k];
  return patch;
}
