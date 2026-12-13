import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

async function component(file, choice) {
  const source = await readFile(new URL(file, import.meta.url), 'utf8');
  const labels = [];
  const DriveMode = () => null;
  const state = { choice: { entry: -1, time: 600, date: '1989-05-30', ...choice }, poll: { instances: [] }, boot: {}, lines: {}, weather: [], vehicles: [] };
  const services = {
    html: (strings, ...values) => ({ strings, values }),
    useStore: () => state,
    useState: initial => [initial, () => {}],
    useEffect: () => {},
    useConfirm: () => [async () => true, null],
    t: text => { labels.push(text); return text; },
    curMap: () => ({ name: 'Test', entry_points: [] }),
    curBus: () => ({ file: 'Vehicles/Test.bus', name: 'Test' }),
    curLine: () => null, curTour: () => null, pickedTrip: () => null,
    noServerBus: () => false, transportRefusal: () => false,
    DriveMode,
  };
  const context = vm.createContext({ console });
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map(match => [match[2], match[1].split(',').map(name => name.trim())]));
  await module.link(specifier => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const name of imports.get(specifier)) this.setExport(name, services[name] ?? (() => null));
  }, { context }));
  await module.evaluate();
  const rendered = module.namespace.StartBar({ step: 'duty', go() {} });
  const visit = node => {
    if (Array.isArray(node)) return node.forEach(visit);
    if (!node?.values) return;
    for (const value of node.values) visit(value);
  };
  visit(rendered);
  return labels;
}

const desktop = '../ui/js/pages/drive-classic.js';

for (const [lan_mode, free, expected] of [
  ['off', false, 'Start the duty'],
  ['off', true, 'Start driving'],
  ['host', false, 'Host and drive'],
  ['host', true, 'Host and drive'],
  ['join', true, 'Join and drive'],
]) {
  test(`start label: ${lan_mode}, free=${free} -> ${expected}`, async () => {
    const labels = await component(desktop, { lan_mode, free });
    assert(labels.includes(expected), `Missing start label: ${expected}`);
    assert(!labels.includes('Start solo driving'));
  });
}
