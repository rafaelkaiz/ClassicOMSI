// A date the picked tour does not run on moves the choice to a tour of that day.
import assert from 'node:assert/strict';
import test from 'node:test';

globalThis.window = globalThis.window || {};
globalThis.requestAnimationFrame = globalThis.requestAnimationFrame || (() => 0);
const { tourForDay } = await import('../ui/js/data.js');

const tour = (id, runs, ...departures) => ({ id, number: id, runs, trips: departures.map((departure) => ({ departure })) });
const weekday = tour('Mo-Fr 2', false, 12 * 3600);
const ended = tour('Sa 1', true, 8 * 3600);
const saturday = tour('Sa 2', true, 13 * 3600);
const noon = 12 * 3600;

test('a tour of another day gives way to one of the day with trips to come', () => {
  assert.equal(tourForDay({ tours: [weekday, ended, saturday] }, 'Mo-Fr 2', noon), saturday);
});

test('with every tour of the day over, the first of them is taken', () => {
  assert.equal(tourForDay({ tours: [weekday, ended] }, 'Mo-Fr 2', noon), ended);
});

test('a tour that runs that day stays, even when it is over', () => {
  assert.equal(tourForDay({ tours: [saturday, ended] }, 'Sa 1', noon), ended);
});

test('a line with no tour that day keeps the picked one', () => {
  assert.equal(tourForDay({ tours: [tour('Mo-Fr 1', false), weekday] }, 'Mo-Fr 2', noon), weekday);
});

test('a line without tours has none', () => {
  assert.equal(tourForDay({ tours: [] }, 'Mo-Fr 2', noon), null);
  assert.equal(tourForDay(undefined, null, noon), null);
});
