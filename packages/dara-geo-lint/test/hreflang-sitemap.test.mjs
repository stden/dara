import assert from 'node:assert/strict';
import test from 'node:test';

import { buildAlternates, generateSitemapXml, validateSitemapXml } from '../src/index.mjs';

const ORIGIN = 'https://acme.example.com';
const XHTML_NS = 'xmlns:xhtml="http://www.w3.org/1999/xhtml"';

test('buildAlternates prefixes non-default locales and adds x-default by default', () => {
  assert.deepEqual(
    buildAlternates({ origin: ORIGIN, path: '/pricing', locales: ['en', 'de', 'fr'], defaultLocale: 'en' }),
    [
      { hreflang: 'en', href: `${ORIGIN}/pricing` },
      { hreflang: 'de', href: `${ORIGIN}/de/pricing` },
      { hreflang: 'fr', href: `${ORIGIN}/fr/pricing` },
      { hreflang: 'x-default', href: `${ORIGIN}/pricing` },
    ]
  );
  assert.deepEqual(
    buildAlternates({ origin: `${ORIGIN}/`, path: '/', locales: ['en', 'de'], defaultLocale: 'en' }),
    [
      { hreflang: 'en', href: `${ORIGIN}/` },
      { hreflang: 'de', href: `${ORIGIN}/de` },
      { hreflang: 'x-default', href: `${ORIGIN}/` },
    ]
  );
});

test('buildAlternates honours a custom localePath, including per-locale domains', () => {
  const everyLocalePrefixed = buildAlternates({
    origin: ORIGIN,
    path: '/docs/',
    locales: ['en', 'de'],
    defaultLocale: 'de',
    localePath: (locale, path) => `/${locale}${path}`,
  });
  assert.deepEqual(everyLocalePrefixed, [
    { hreflang: 'en', href: `${ORIGIN}/en/docs/` },
    { hreflang: 'de', href: `${ORIGIN}/de/docs/` },
    { hreflang: 'x-default', href: `${ORIGIN}/de/docs/` },
  ]);

  const perDomain = buildAlternates({
    origin: ORIGIN,
    path: '/about',
    locales: ['en-GB', 'de-AT'],
    defaultLocale: 'en-GB',
    localePath: (locale, path) => (locale === 'de-AT' ? `https://acme.example.org${path}` : path),
  });
  assert.deepEqual(perDomain.map((alt) => alt.href), [
    `${ORIGIN}/about`,
    'https://acme.example.org/about',
    `${ORIGIN}/about`,
  ]);
});

test('buildAlternates rejects invalid origins, paths, and locale lists', () => {
  const ok = { origin: ORIGIN, path: '/', locales: ['en', 'de'], defaultLocale: 'en' };
  assert.throws(() => buildAlternates({ ...ok, origin: 'acme.example.com' }), /buildAlternates: origin must be/);
  assert.throws(() => buildAlternates({ ...ok, path: 'pricing' }), /path must start with "\/"/);
  assert.throws(() => buildAlternates({ ...ok, path: undefined }), /path must start with "\/"/);
  assert.throws(() => buildAlternates({ ...ok, locales: [] }), /locales must be a non-empty array/);
  assert.throws(() => buildAlternates({ ...ok, locales: 'en' }), /locales must be a non-empty array/);
  assert.throws(() => buildAlternates({ ...ok, locales: ['en', 'en_US'] }), /invalid hreflang locale "en_US"/);
  assert.throws(() => buildAlternates({ ...ok, locales: ['en', 'x-default'] }), /invalid hreflang locale "x-default"/);
  assert.throws(() => buildAlternates({ ...ok, locales: ['en', 'de', 'en'] }), /duplicate locale "en"/);
  assert.throws(() => buildAlternates({ ...ok, defaultLocale: 'fr' }), /defaultLocale "fr" is not in locales/);
  assert.throws(
    () => buildAlternates({ ...ok, localePath: () => 'javascript:alert(1)' }),
    /buildAlternates: href for "en" must be/
  );
});

test('generateSitemapXml output is unchanged for entries without alternates', () => {
  const xml = generateSitemapXml(ORIGIN, ['/', { path: '/docs', lastmod: '2026-12-09' }]);
  assert.equal(
    xml,
    [
      '<?xml version="1.0" encoding="UTF-8"?>',
      '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">',
      '  <url>',
      `    <loc>${ORIGIN}/</loc>`,
      '  </url>',
      '  <url>',
      `    <loc>${ORIGIN}/docs</loc>`,
      '    <lastmod>2026-12-09</lastmod>',
      '  </url>',
      '</urlset>',
      '',
    ].join('\n')
  );
  assert.equal(generateSitemapXml(ORIGIN, new Set(['/'])), generateSitemapXml(ORIGIN, ['/']));
});

test('generateSitemapXml emits xhtml:link alternates and declares the xhtml namespace', () => {
  const locales = ['en', 'de'];
  const entries = locales.map((locale) => {
    const alternates = buildAlternates({ origin: ORIGIN, path: '/pricing', locales, defaultLocale: 'en' });
    return { url: alternates.find((alt) => alt.hreflang === locale).href, alternates };
  });
  entries.push({ url: `${ORIGIN}/search?q=a&b`, alternates: [] });
  const xml = generateSitemapXml(ORIGIN, entries);

  assert.ok(xml.includes(`<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" ${XHTML_NS}>`));
  assert.equal(xml.match(/<xhtml:link /g).length, 6);
  assert.ok(
    xml.includes(`    <xhtml:link rel="alternate" hreflang="de" href="${ORIGIN}/de/pricing"/>`),
    'each alternate is a self-closing xhtml:link'
  );
  assert.ok(xml.includes(`<xhtml:link rel="alternate" hreflang="x-default" href="${ORIGIN}/pricing"/>`));
  assert.ok(xml.includes(`<loc>${ORIGIN}/search?q=a&amp;b</loc>`));
  assert.deepEqual(validateSitemapXml(xml), []);
});

test('generateSitemapXml escapes alternate hrefs and rejects invalid alternates', () => {
  const xml = generateSitemapXml(ORIGIN, [
    { path: '/', alternates: [{ hreflang: 'en', href: `${ORIGIN}/?a=1&b=2` }] },
  ]);
  assert.ok(xml.includes(`href="${ORIGIN}/?a=1&amp;b=2"`));

  assert.throws(
    () => generateSitemapXml(ORIGIN, [{ path: '/', alternates: [{ hreflang: 'en', href: '/relative' }] }]),
    /Invalid sitemap alternate href: \/relative/
  );
  assert.throws(
    () => generateSitemapXml(ORIGIN, [{ path: '/', alternates: [{ hreflang: 'en_US', href: ORIGIN }] }]),
    /Invalid sitemap alternate hreflang: en_US/
  );
});

test('generateSitemapXml formats a real Date lastmod and rejects an invalid Date', () => {
  const xml = generateSitemapXml(ORIGIN, [
    { path: '/changelog', lastmod: new Date('2026-12-09T10:11:12.345Z') },
  ]);
  assert.ok(xml.includes('<lastmod>2026-12-09T10:11:12Z</lastmod>'));
  assert.deepEqual(validateSitemapXml(xml), []);

  assert.throws(
    () => generateSitemapXml(ORIGIN, [{ path: '/', lastmod: new Date('not a date') }]),
    /Invalid sitemap lastmod Date/
  );
});
