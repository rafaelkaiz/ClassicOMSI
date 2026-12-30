import test from 'node:test';
import assert from 'node:assert/strict';
import { systemLanguage, advice, answers, asksFirst } from '../ui/js/first-answers.js';

const KEYS = ['ai_max_random'];
const presets = [
  { name: 'Low', settings: { graphics: 'classic', msaa: 1, ai_max_random: 40 } },
  { name: 'Medium', settings: { graphics: 'classic_plus', msaa: 2, ai_max_random: 75 } },
  { name: 'Extra', settings: { graphics: 'classic_plus', msaa: 4, ai_max_random: 200 } },
];

test('the advice follows the graphics card, the streets the processor too', () => {
  assert.deepEqual(advice('Low', 16), { picture: 0, streets: 0, presets: ['Low', 'Medium', 'High'] });
  assert.deepEqual(advice('Medium', 16), { picture: 1, streets: 1, presets: ['Low', 'Medium', 'High'] });
  assert.deepEqual(advice('Extra', 16), { picture: 2, streets: 2, presets: ['Low', 'Medium', 'Extra'] });
  assert.equal(advice('Extra', 8).streets, 1);
  assert.equal(advice('Extra', 4).streets, 0);
});

test('the picture comes from one preset and the traffic from another', () => {
  assert.deepEqual(answers(presets, ['Low', 'Medium', 'Extra'], 2, 0, true, false, KEYS), { graphics: 'classic_plus', msaa: 4, ai_max_random: 40, discord_status: true });
  assert.deepEqual(answers(presets, ['Low', 'Medium', 'Extra'], 2, 1, false, true, KEYS), { graphics: 'modern', window_reflections: 'medium', msaa: 4, ai_max_random: 75, discord_status: false });
  assert.equal(answers(presets, ['Low', 'Medium', 'High'], 2, 1, false, true, KEYS).window_reflections, 'low');
  assert.equal(answers(presets, ['Low', 'Medium', 'Extra'], 1, 1, false, true, KEYS).graphics, 'classic_plus');
  assert.deepEqual(answers([], ['Low', 'Medium', 'High'], 1, 1, false, false, KEYS), { discord_status: false });
});

test('the questions come once, on the first start, or when asked for', () => {
  const s = { ready: true, settings: {}, page: 'drive', boot: { first_start: true } };
  assert.equal(asksFirst(s, false), true);
  assert.equal(asksFirst(s, true), false);
  assert.equal(asksFirst({ ...s, page: 'setup' }, false), false);
  assert.equal(asksFirst({ ...s, boot: { first_start: false } }, false), false);
  assert.equal(asksFirst({ ...s, boot: { first_start: false }, firstQuestions: true }, true), true);
});

test('the welcome starts in the language of the computer', () => {
  const all = [['ENG', 'en'], ['ESP', 'es'], ['PTB', 'pt'], ['PTG', 'pt-pt'], ['ZHS', 'zh'], ['ZHT', 'zh-tw']].map(([code, iso]) => ({ code, iso }));
  assert.deepEqual(['es-MX', 'pt-PT', 'pt-BR', 'zh-HK', 'zh-CN', 'xx', ''].map((x) => systemLanguage(all, x)), ['ESP', 'PTG', 'PTB', 'ZHT', 'ZHS', null, null]);
});
