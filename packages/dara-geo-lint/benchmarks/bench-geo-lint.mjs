import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { performance } from 'node:perf_hooks';
import {
  auditStaticSite,
  buildAlternates,
  generateLlmsTxt,
  generateRobotsTxt,
  generateSitemapXml,
  jsonLdGraph,
  lintHtmlCsp,
  localBusiness,
  serializeJsonLd,
  webSite,
} from '../src/index.mjs';

function bench(name, iterations, fn) {
  const start = performance.now();
  for (let i = 0; i < iterations; i += 1) {
    fn();
  }
  const elapsedMs = performance.now() - start;
  const usPerOp = ((elapsedMs * 1000) / iterations).toFixed(2);
  console.log(`${name.padEnd(24)} ${iterations} iters in ${elapsedMs.toFixed(2)}ms (${usPerOp} us/op)`);
}

const sampleHtml =
  '<!doctype html><html><head>' +
  '<script type="application/ld+json">{"@context":"https://schema.org","name":"Acme"}</script>' +
  '<script src="/app.js" defer></script></head><body><a href="https://acme.example.com">Docs</a></body></html>';

const llmsInput = {
  title: 'Acme Platform',
  summary: 'Synthetic developer docs',
  sections: [
    {
      heading: 'API',
      links: [{ title: 'MCP', url: 'https://acme.example.com/mcp', note: 'Remote MCP' }],
    },
  ],
};

bench('generateLlmsTxt', 5000, () => generateLlmsTxt(llmsInput));
bench('generateSitemapXml', 5000, () => generateSitemapXml('https://acme.example.com', ['/', '/docs']));
bench('lintHtmlCsp', 5000, () => lintHtmlCsp(sampleHtml));

const businessInput = {
  id: 'https://acme.example.com/#localbusiness',
  name: 'Acme Repairs',
  url: 'https://acme.example.com/',
  telephone: '+1-555-0100',
  address: { addressLocality: 'Example City', addressCountry: 'ZZ' },
  geo: { latitude: 10.5, longitude: -20.25 },
  openingHours: [{ dayOfWeek: ['Monday', 'Friday'], opens: '09:00', closes: '18:00' }],
};
const locales = ['en', 'de', 'fr'];
const localizedEntries = ['/', '/pricing', '/docs'].flatMap((path) => {
  const alternates = buildAlternates({ origin: 'https://acme.example.com', path, locales, defaultLocale: 'en' });
  return alternates.slice(0, -1).map((alt) => ({ url: alt.href, lastmod: new Date(0), alternates }));
});

bench('localBusiness+graph', 5000, () =>
  jsonLdGraph([localBusiness(businessInput), webSite({ name: 'Acme', url: 'https://acme.example.com/' })])
);
bench('serializeJsonLd', 5000, () => serializeJsonLd({ name: 'Acme </script> & <b>', items: localizedEntries }));
bench('buildAlternates', 5000, () =>
  buildAlternates({ origin: 'https://acme.example.com', path: '/pricing', locales, defaultLocale: 'en' })
);
bench('sitemap+alternates', 2000, () => generateSitemapXml('https://acme.example.com', localizedEntries));

const dir = mkdtempSync(join(tmpdir(), 'dara-geo-bench-'));
try {
  writeFileSync(join(dir, 'index.html'), sampleHtml);
  writeFileSync(join(dir, 'llms.txt'), generateLlmsTxt(llmsInput));
  writeFileSync(join(dir, 'sitemap.xml'), generateSitemapXml('https://acme.example.com', ['/']));
  writeFileSync(
    join(dir, 'robots.txt'),
    generateRobotsTxt({ sitemapUrl: 'https://acme.example.com/sitemap.xml' })
  );
  bench('auditStaticSite', 500, () => auditStaticSite(dir));
} finally {
  rmSync(dir, { recursive: true, force: true });
}
