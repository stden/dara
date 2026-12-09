# dara-geo-lint

Zero-dependency Node 22+ ESM toolkit and CLI for Generative Engine Optimization (GEO), SEO discovery files, strict Content-Security-Policy (CSP) HTML linting, and static asset performance budgets:

- **GEO / SEO / MCP Generators & Validators**: `llms.txt`, `sitemap.xml`, `robots.txt`, and `.well-known/mcp.json`
- **Strict CSP HTML Linter** (`lintHtmlCsp`): blocks inline `<script>` without `src`, `on*` inline event attributes, and `javascript:` / `data:text/html` URLs
- **Asset Performance Budget** (`checkPerfBudget`): enforces per-extension and total static bundle byte ceilings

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
