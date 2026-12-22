import { performance } from 'node:perf_hooks';
import {
  breadcrumbSchema,
  canonicalUrl,
  eventSchema,
  faqPageSchema,
  graphSchema,
  hreflangLinks,
  localBusinessSchema,
  offerCatalogSchema,
  organizationSchema,
  serializeJsonLd,
  serviceSchema,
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

const org = organizationSchema({
  id: 'https://acme.example.com/#org',
  name: 'Acme Studio',
  url: 'https://acme.example.com',
  logo: 'https://acme.example.com/logo.png',
  sameAs: ['https://github.com/acme'],
  email: 'hello@acme.example.com',
});

const biz = localBusinessSchema({
  id: 'https://acme.example.com/#biz',
  name: 'Acme Studio Tallinn',
  url: 'https://acme.example.com',
  addressLocality: 'Tallinn',
  addressCountry: 'EE',
  streetAddress: 'Main 1',
  priceRange: '$$',
});

const service = serviceSchema({
  name: 'SEO Audit',
  description: 'Full technical SEO & GEO audit',
  url: 'https://acme.example.com/audit',
  providerId: 'https://acme.example.com/#org',
  price: 290,
  currency: 'EUR',
});

const catalog = offerCatalogSchema({ name: 'Services', items: [service] });
const faq = faqPageSchema([
  { question: 'How fast?', answer: 'Under 50ms.' },
  { question: 'Safe for script tags?', answer: 'Yes, escapes </script> & U+2028.' },
]);
const crumbs = breadcrumbSchema([
  { name: 'Home', url: 'https://acme.example.com/' },
  { name: 'Services', url: 'https://acme.example.com/services' },
]);
const event = eventSchema({
  name: 'Acme Tech Meetup',
  description: 'Engineering deep dive',
  url: 'https://acme.example.com/events/meetup',
  startDate: '2026-12-20T18:00:00Z',
  endDate: '2026-12-20T20:00:00Z',
  locationName: 'Hall A',
  locationAddress: 'Main 1, Tallinn',
  organizerName: 'Acme Club',
  performerName: 'Ada Lovelace',
  price: 0,
  currency: 'EUR',
});
const fullGraph = graphSchema([org, biz, catalog, faq, crumbs, event]);

bench('canonicalUrl', 20000, () =>
  canonicalUrl('https://acme.example.com/ignored', '/pricing/?utm=1#top')
);
bench('hreflangLinks', 10000, () =>
  hreflangLinks('https://acme.example.com', { en: '/', et: '/et/', ru: '/ru/' }, 'en')
);
bench('buildGraphSchema', 10000, () =>
  graphSchema([
    organizationSchema({ name: 'Acme', url: 'https://acme.example.com' }),
    serviceSchema({
      name: 'Audit',
      description: 'SEO audit',
      url: 'https://acme.example.com/audit',
      price: 290,
    }),
  ])
);
bench('serializeJsonLd (full graph)', 10000, () => serializeJsonLd(fullGraph));
