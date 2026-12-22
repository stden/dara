import { performance } from 'node:perf_hooks';
import {
  auditLocaleCompleteness,
  createLocaleStore,
  normalizeLocale,
  pickLocale,
  translateWithFallback,
} from '../src/index.mjs';

function bench(name, iterations, fn) {
  const start = performance.now();
  for (let i = 0; i < iterations; i += 1) {
    fn();
  }
  const elapsedMs = performance.now() - start;
  const usPerOp = ((elapsedMs * 1000) / iterations).toFixed(2);
  console.log(
    `${name.padEnd(28)} ${iterations} iters in ${elapsedMs.toFixed(2)}ms (${usPerOp} us/op)`
  );
}

const supported = ['en', 'et', 'ru', 'fi', 'de'];
const record = {
  en: 'Garden Maintenance',
  et: 'Aiahooldus',
  ru: 'Уход за садом',
  fi: 'Puutarhanhoito',
};
const dictionary = {
  hero_title: 'Professional Services',
  cta_label: 'Request Quote',
  empty_override: '   ',
};

bench('normalizeLocale', 50000, () => normalizeLocale('ET_ee', supported, 'en'));
bench('pickLocale', 50000, () => pickLocale(record, 'et', 'en'));
bench('translateWithFallback', 50000, () =>
  translateWithFallback(dictionary, 'hero_title', 'Default')
);
bench('auditLocaleCompleteness', 20000, () =>
  auditLocaleCompleteness(record, supported)
);

const store = createLocaleStore(supported, 'en');
let observed = 0;
const unsub = store.subscribe(() => {
  observed += 1;
});
let toggle = false;
bench('createLocaleStore.set', 20000, () => {
  toggle = !toggle;
  store.set(toggle ? 'et-EE' : 'ru-RU');
});
unsub();
if (observed === 0) {
  throw new Error('locale store subscriber was never invoked');
}
