# dara-geo-lint

Zero-dependency Node 22+ ESM toolkit and CLI for Generative Engine Optimization (GEO), SEO discovery files, strict Content-Security-Policy (CSP) HTML linting, and static asset performance budgets:

- **GEO / SEO / MCP Generators & Validators**: `llms.txt`, `sitemap.xml`, `robots.txt`, and `.well-known/mcp.json`
- **Strict CSP HTML Linter** (`lintHtmlCsp`): blocks inline `<script>` without `src`, `on*` inline event attributes, and `javascript:` / `data:text/html` URLs
- **Asset Performance Budget** (`checkPerfBudget`): enforces per-extension and total static bundle byte ceilings
- **Script-safe JSON-LD** (`serializeJsonLd`, `renderJsonLdScript`): escapes `<`, `>`, `&`, U+2028 and U+2029 so the JSON cannot close the `<script>` element; rejects non-object roots, BigInt, cycles, `NaN`, and infinite numbers
- **Schema.org builders** (`organization`, `localBusiness`, `breadcrumbList`, `faqPage`, `webSite`, `jsonLdGraph`): plain objects with validated names, URLs, address, phone, coordinates, and opening hours
- **hreflang alternates** (`buildAlternates`): one entry per locale plus `x-default`, reusable for `<link rel="alternate">` tags and sitemap `<xhtml:link>` entries

## Example

```js
import { generateLlmsTxt, lintHtmlCsp } from 'dara-geo-lint';

const llms = generateLlmsTxt({
  title: 'Acme Cloud Platform',
  summary: 'API-first developer tooling and Remote MCP connectors.',
  sections: [
    {
      heading: 'Documentation',
      links: [{ title: 'API Reference', url: 'https://acme.example.com/docs/api', note: 'OpenAPI & OAuth 2.1' }],
    },
  ],
});

const issues = lintHtmlCsp('<!doctype html><script src="/assets/app.js" defer></script>');
console.log(llms.startsWith('# Acme Cloud Platform'), issues.length === 0);
```

## Structured data, hreflang, and localized sitemaps

```js
import {
  buildAlternates,
  faqPage,
  generateSitemapXml,
  jsonLdGraph,
  localBusiness,
  renderJsonLdScript,
  webSite,
} from 'dara-geo-lint';

const origin = 'https://acme.example.com';

// JSON-LD: builders validate input and return plain objects; spread a result
// to add any other schema.org property.
const business = localBusiness({
  id: `${origin}/#business`,
  name: 'Acme Repairs',
  url: `${origin}/`,
  telephone: '+1-555-0100',
  address: { streetAddress: '1 Example Street', addressLocality: 'Example City', addressCountry: 'ZZ' },
  geo: { latitude: 10.5, longitude: -20.25 },
  openingHours: [{ dayOfWeek: ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday'], opens: '09:00', closes: '18:00' }],
  areaServed: [{ '@type': 'City', name: 'Example City' }],
  availableLanguage: ['en', 'de'],
});
const site = webSite({ name: 'Acme Repairs', url: `${origin}/`, publisherId: business['@id'] });
const faq = faqPage({ items: [{ question: 'Do you work weekends?', answer: 'No, Monday to Friday only.' }] });
const headHtml = renderJsonLdScript(jsonLdGraph([business, site, faq]));

// hreflang: the default locale stays unprefixed; pass `localePath` for other schemes.
const locales = ['en', 'de'];
const alternates = buildAlternates({ origin, path: '/pricing', locales, defaultLocale: 'en' });
// [{ hreflang: 'en', href: 'https://acme.example.com/pricing' },
//  { hreflang: 'de', href: 'https://acme.example.com/de/pricing' },
//  { hreflang: 'x-default', href: 'https://acme.example.com/pricing' }]
const linkTags = alternates.map((alt) => `<link rel="alternate" hreflang="${alt.hreflang}" href="${alt.href}">`);

// Sitemap: one <url> per localized page, each listing every alternate.
// Only pass a lastmod you actually know; never the build time.
const sitemap = generateSitemapXml(
  origin,
  alternates
    .filter((alt) => alt.hreflang !== 'x-default')
    .map((alt) => ({ url: alt.href, lastmod: new Date('2026-01-15T08:00:00Z'), alternates }))
);
console.log(headHtml.length > 0, linkTags.length === 3, sitemap.includes('<xhtml:link'));
```
