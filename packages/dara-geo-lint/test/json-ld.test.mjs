import assert from 'node:assert/strict';
import test from 'node:test';

import {
  breadcrumbList,
  faqPage,
  jsonLdGraph,
  lintHtmlCsp,
  localBusiness,
  organization,
  renderJsonLdScript,
  serializeJsonLd,
  webSite,
} from '../src/index.mjs';

const ORIGIN = 'https://acme.example.com';

const ACME_ADDRESS = {
  streetAddress: '1 Example Street',
  addressLocality: 'Example City',
  addressRegion: 'Example County',
  postalCode: '00000',
  addressCountry: 'ZZ',
};

test('serializeJsonLd escapes every character that can break out of a script element', () => {
  const value = {
    name: 'Acme </script><script>alert(1)</script> & <!-- Alice -->',
    note: 'line\u2028separator\u2029paragraph',
    ok: 'a > b',
  };
  const json = serializeJsonLd(value);

  for (const raw of ['<', '>', '&', '\u2028', '\u2029']) {
    assert.equal(json.includes(raw), false, `raw ${JSON.stringify(raw)} must be escaped`);
  }
  assert.match(json, /\\u003c\/script\\u003e/);
  assert.match(json, /\\u0026/);
  assert.match(json, /\\u2028/);
  assert.match(json, /\\u2029/);
  assert.deepEqual(JSON.parse(json), value);
});

test('serializeJsonLd accepts objects and arrays and drops undefined properties', () => {
  assert.equal(serializeJsonLd({ a: 1, skipped: undefined }), '{"a":1}');
  assert.equal(serializeJsonLd([{ a: 1 }]), '[{"a":1}]');
  assert.equal(
    serializeJsonLd({ when: new Date('2026-01-02T03:04:05Z') }),
    '{"when":"2026-01-02T03:04:05.000Z"}'
  );
});

test('serializeJsonLd rejects input that JSON cannot represent faithfully', () => {
  for (const root of [undefined, null, 42, 'text', true, () => {}, Symbol('x')]) {
    assert.throws(() => serializeJsonLd(root), TypeError);
  }
  assert.throws(() => serializeJsonLd({ big: 1n }), TypeError);
  assert.throws(() => serializeJsonLd({ lat: Number.NaN }), /finite/);
  assert.throws(() => serializeJsonLd({ lat: Number.POSITIVE_INFINITY }), /finite/);
  const cyclic = { name: 'Acme' };
  cyclic.self = cyclic;
  assert.throws(() => serializeJsonLd(cyclic), TypeError);
});

test('renderJsonLdScript output passes the strict CSP HTML lint', () => {
  const html = renderJsonLdScript({ name: '</script><script>alert(1)</script>' });
  assert.match(html, /^<script type="application\/ld\+json">\{.*\}<\/script>$/);
  assert.deepEqual(lintHtmlCsp(html), []);
});

test('organization builds a minimal node and validates required fields and URLs', () => {
  assert.deepEqual(organization({ name: ' Acme Corp ', url: `${ORIGIN}/` }), {
    '@context': 'https://schema.org',
    '@type': 'Organization',
    name: 'Acme Corp',
    url: `${ORIGIN}/`,
  });

  assert.throws(() => organization({ url: ORIGIN }), /organization: name is required/);
  assert.throws(() => organization({ name: '  ', url: ORIGIN }), /name is required/);
  assert.throws(() => organization({ name: 'Acme' }), /organization: url must be an absolute/);
  assert.throws(() => organization({ name: 'Acme', url: '/relative' }), /url must be/);
  assert.throws(
    () => organization({ name: 'Acme', url: ORIGIN, logo: 'javascript:alert(1)' }),
    /logo must be/
  );
  assert.throws(
    () => organization({ name: 'Acme', url: ORIGIN, sameAs: ['https://social.example.org/acme', 'nope'] }),
    /sameAs\[1\] must be/
  );
  assert.throws(
    () => organization({ name: 'Acme', url: ORIGIN, address: { addressCountry: 'ZZ' } }),
    /address.addressLocality is required/
  );
});

test('organization keeps optional fields and drops empty ones', () => {
  const node = organization({
    id: `${ORIGIN}/#organization`,
    name: 'Acme Corp',
    alternateName: ['Acme'],
    url: `${ORIGIN}/`,
    description: 'Synthetic tooling vendor',
    logo: `${ORIGIN}/logo.svg`,
    image: `${ORIGIN}/cover.webp`,
    email: 'hello@example.com',
    telephone: '+1-555-0100',
    address: { addressLocality: 'Example City', addressCountry: 'ZZ' },
    sameAs: ['https://social.example.org/acme'],
  });
  assert.deepEqual(node, {
    '@context': 'https://schema.org',
    '@type': 'Organization',
    '@id': `${ORIGIN}/#organization`,
    name: 'Acme Corp',
    alternateName: ['Acme'],
    url: `${ORIGIN}/`,
    description: 'Synthetic tooling vendor',
    logo: `${ORIGIN}/logo.svg`,
    image: `${ORIGIN}/cover.webp`,
    email: 'hello@example.com',
    telephone: '+1-555-0100',
    address: { '@type': 'PostalAddress', addressLocality: 'Example City', addressCountry: 'ZZ' },
    sameAs: ['https://social.example.org/acme'],
  });

  const sparse = organization({ name: 'Acme', url: ORIGIN, sameAs: [], email: null });
  assert.equal('sameAs' in sparse, false);
  assert.equal('email' in sparse, false);
});

test('localBusiness requires a telephone and a postal address', () => {
  const base = { name: 'Acme Repairs', url: `${ORIGIN}/`, telephone: '+1-555-0100', address: ACME_ADDRESS };
  assert.throws(() => localBusiness({ ...base, telephone: undefined }), /localBusiness: telephone is required/);
  assert.throws(() => localBusiness({ ...base, telephone: ' ' }), /telephone is required/);
  assert.throws(() => localBusiness({ ...base, address: undefined }), /localBusiness: address is required/);
  assert.throws(
    () => localBusiness({ ...base, address: { addressLocality: 'Example City' } }),
    /address.addressCountry must be a two-letter ISO 3166-1 code/
  );
  assert.throws(
    () => localBusiness({ ...base, address: { addressLocality: 'Example City', addressCountry: 'Zedland' } }),
    /two-letter/
  );

  assert.deepEqual(localBusiness(base), {
    '@context': 'https://schema.org',
    '@type': 'LocalBusiness',
    name: 'Acme Repairs',
    url: `${ORIGIN}/`,
    telephone: '+1-555-0100',
    address: { '@type': 'PostalAddress', ...ACME_ADDRESS },
  });
});

test('localBusiness maps geo, opening hours, and local reach fields', () => {
  const node = localBusiness({
    type: ['LocalBusiness', 'ProfessionalService'],
    id: `${ORIGIN}/#localbusiness`,
    name: 'Acme Repairs',
    url: `${ORIGIN}/`,
    telephone: '+1-555-0100',
    email: 'alice@example.com',
    priceRange: '$$',
    address: ACME_ADDRESS,
    geo: { latitude: 10.5, longitude: -20.25 },
    openingHours: [
      { dayOfWeek: ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday'], opens: '09:00', closes: '18:00' },
      { dayOfWeek: ['Saturday'], opens: '10:00:00', closes: '14:30' },
    ],
    sameAs: ['https://maps.example.org/acme'],
    areaServed: [{ '@type': 'City', name: 'Example City' }, 'Example County'],
    availableLanguage: ['en', 'de'],
  });

  assert.deepEqual(node['@type'], ['LocalBusiness', 'ProfessionalService']);
  assert.equal(node['@id'], `${ORIGIN}/#localbusiness`);
  assert.equal(node.priceRange, '$$');
  assert.deepEqual(node.geo, { '@type': 'GeoCoordinates', latitude: 10.5, longitude: -20.25 });
  assert.deepEqual(node.openingHoursSpecification, [
    {
      '@type': 'OpeningHoursSpecification',
      dayOfWeek: ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday'],
      opens: '09:00',
      closes: '18:00',
    },
    { '@type': 'OpeningHoursSpecification', dayOfWeek: ['Saturday'], opens: '10:00:00', closes: '14:30' },
  ]);
  assert.deepEqual(node.sameAs, ['https://maps.example.org/acme']);
  assert.deepEqual(node.areaServed, [{ '@type': 'City', name: 'Example City' }, 'Example County']);
  assert.deepEqual(node.availableLanguage, ['en', 'de']);
  assert.equal('openingHours' in node, false);
});

test('localBusiness rejects malformed geo coordinates and opening hours', () => {
  const base = { name: 'Acme Repairs', url: ORIGIN, telephone: '+1-555-0100', address: ACME_ADDRESS };
  assert.throws(() => localBusiness({ ...base, geo: { latitude: 91, longitude: 0 } }), /geo.latitude/);
  assert.throws(() => localBusiness({ ...base, geo: { latitude: 0, longitude: -181 } }), /geo.longitude/);
  assert.throws(() => localBusiness({ ...base, geo: { latitude: '10', longitude: 0 } }), /geo.latitude/);
  assert.throws(() => localBusiness({ ...base, geo: { latitude: Number.NaN, longitude: 0 } }), /geo.latitude/);

  const hours = (spec) => localBusiness({ ...base, openingHours: [spec] });
  assert.throws(() => hours({ dayOfWeek: [], opens: '09:00', closes: '17:00' }), /openingHours\[0\].dayOfWeek/);
  assert.throws(() => hours({ dayOfWeek: 'Monday', opens: '09:00', closes: '17:00' }), /dayOfWeek/);
  assert.throws(() => hours({ dayOfWeek: ['Mon'], opens: '09:00', closes: '17:00' }), /unknown day "Mon"/);
  assert.throws(() => hours({ dayOfWeek: ['Monday'], opens: '9:00', closes: '17:00' }), /openingHours\[0\].opens/);
  assert.throws(() => hours({ dayOfWeek: ['Monday'], opens: '09:00', closes: '24:00' }), /openingHours\[0\].closes/);
  assert.deepEqual(hours({ dayOfWeek: ['PublicHolidays'], opens: '00:00', closes: '23:59' }).openingHoursSpecification[0].dayOfWeek, [
    'PublicHolidays',
  ]);
});

test('breadcrumbList resolves paths against the origin and keeps absolute URLs', () => {
  assert.deepEqual(
    breadcrumbList({
      origin: ORIGIN,
      items: [
        { name: 'Home', path: '/' },
        { name: 'Docs', path: '/docs' },
        { name: 'Partner', path: 'https://partner.example.org/acme' },
      ],
    }),
    {
      '@context': 'https://schema.org',
      '@type': 'BreadcrumbList',
      itemListElement: [
        { '@type': 'ListItem', position: 1, name: 'Home', item: `${ORIGIN}/` },
        { '@type': 'ListItem', position: 2, name: 'Docs', item: `${ORIGIN}/docs` },
        { '@type': 'ListItem', position: 3, name: 'Partner', item: 'https://partner.example.org/acme' },
      ],
    }
  );

  assert.throws(() => breadcrumbList({ origin: ORIGIN, items: [] }), /breadcrumbList: items must be a non-empty array/);
  assert.throws(() => breadcrumbList({ origin: ORIGIN }), /items must be a non-empty array/);
  assert.throws(() => breadcrumbList({ origin: ORIGIN, items: [{ path: '/' }] }), /items\[0\].name is required/);
  assert.throws(() => breadcrumbList({ items: [{ name: 'Docs', path: '/docs' }] }), /items\[0\].path/);
  assert.throws(() => breadcrumbList({ origin: ORIGIN, items: [{ name: 'Docs' }] }), /items\[0\].path/);
  assert.throws(() => breadcrumbList({ origin: ORIGIN, items: [{ name: 'Docs', path: '' }] }), /items\[0\].path/);
  assert.throws(
    () => breadcrumbList({ origin: ORIGIN, items: [{ name: 'Mail', path: 'mailto:alice@example.com' }] }),
    /items\[0\].path/
  );
});

test('faqPage builds question and answer entities with optional url and language', () => {
  const items = [
    { question: 'Does Acme ship worldwide?', answer: 'Yes, Acme ships to every region.' },
    { question: 'Who answers support?', answer: 'Alice and Bob.' },
  ];
  assert.deepEqual(faqPage({ items }), {
    '@context': 'https://schema.org',
    '@type': 'FAQPage',
    mainEntity: [
      {
        '@type': 'Question',
        name: 'Does Acme ship worldwide?',
        acceptedAnswer: { '@type': 'Answer', text: 'Yes, Acme ships to every region.' },
      },
      { '@type': 'Question', name: 'Who answers support?', acceptedAnswer: { '@type': 'Answer', text: 'Alice and Bob.' } },
    ],
  });

  const localized = faqPage({ items, url: `${ORIGIN}/de/faq`, inLanguage: 'de' });
  assert.equal(localized.url, `${ORIGIN}/de/faq`);
  assert.equal(localized.inLanguage, 'de');

  assert.throws(() => faqPage({ items: [] }), /faqPage: items must be a non-empty array/);
  assert.throws(() => faqPage({}), /items must be a non-empty array/);
  assert.throws(() => faqPage({ items: [{ question: 'Q?', answer: '' }] }), /items\[0\].answer is required/);
  assert.throws(() => faqPage({ items: [{ answer: 'A' }] }), /items\[0\].question is required/);
  assert.throws(() => faqPage({ items, url: 'faq' }), /faqPage: url must be/);
});

test('webSite links its publisher by @id and validates name and url', () => {
  assert.deepEqual(
    webSite({
      id: `${ORIGIN}/#website`,
      name: 'Acme Docs',
      alternateName: 'Acme',
      url: `${ORIGIN}/`,
      description: 'Synthetic documentation portal',
      inLanguage: ['en', 'de'],
      publisherId: `${ORIGIN}/#organization`,
    }),
    {
      '@context': 'https://schema.org',
      '@type': 'WebSite',
      '@id': `${ORIGIN}/#website`,
      name: 'Acme Docs',
      alternateName: 'Acme',
      url: `${ORIGIN}/`,
      description: 'Synthetic documentation portal',
      inLanguage: ['en', 'de'],
      publisher: { '@id': `${ORIGIN}/#organization` },
    }
  );
  assert.deepEqual(webSite({ name: 'Acme', url: ORIGIN }), {
    '@context': 'https://schema.org',
    '@type': 'WebSite',
    name: 'Acme',
    url: ORIGIN,
  });
  assert.throws(() => webSite({ url: ORIGIN }), /webSite: name is required/);
  assert.throws(() => webSite({ name: 'Acme', url: 'ftp://example.com' }), /webSite: url must be/);
});

test('jsonLdGraph hoists one @context over the builder nodes', () => {
  const org = organization({ id: `${ORIGIN}/#organization`, name: 'Acme Corp', url: `${ORIGIN}/` });
  const site = webSite({ name: 'Acme', url: `${ORIGIN}/`, publisherId: org['@id'] });
  const graph = jsonLdGraph([org, site, { '@type': 'WebPage', url: `${ORIGIN}/` }]);

  assert.equal(graph['@context'], 'https://schema.org');
  assert.equal(graph['@graph'].length, 3);
  for (const node of graph['@graph']) {
    assert.equal('@context' in node, false);
  }
  assert.equal(graph['@graph'][1].publisher['@id'], `${ORIGIN}/#organization`);
  assert.equal(org['@context'], 'https://schema.org', 'input nodes are not mutated');
  assert.throws(() => jsonLdGraph([]), /jsonLdGraph: nodes must be a non-empty array/);
  assert.throws(() => jsonLdGraph(), /non-empty array/);
});
