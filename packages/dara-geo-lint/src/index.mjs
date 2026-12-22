import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { extname, join, relative } from 'node:path';

import { isHreflangLocale, X_DEFAULT } from './hreflang.mjs';
import { isValidHttpUrl } from './validate.mjs';

export { buildAlternates } from './hreflang.mjs';
export {
  breadcrumbList,
  faqPage,
  jsonLdGraph,
  localBusiness,
  organization,
  renderJsonLdScript,
  serializeJsonLd,
  webSite,
} from './json-ld.mjs';

const SITEMAP_NAMESPACE = 'http://www.sitemaps.org/schemas/sitemap/0.9';
const XHTML_NAMESPACE = 'http://www.w3.org/1999/xhtml';

export const DiscoveryFile = Object.freeze({
  LLMS_TXT: 'llms.txt',
  SITEMAP_XML: 'sitemap.xml',
  ROBOTS_TXT: 'robots.txt',
  MCP_JSON: '.well-known/mcp.json',
});

export const CspRule = Object.freeze({
  INVALID_JSON_LD: 'invalid-json-ld',
  NO_INLINE_SCRIPT: 'no-inline-script',
  NO_HYBRID_SCRIPT: 'no-hybrid-script',
  NO_INLINE_EVENT_HANDLER: 'no-inline-event-handler',
  NO_IFRAME_SRCDOC: 'no-iframe-srcdoc',
  NO_DANGEROUS_URI: 'no-dangerous-uri',
});

export const CliCommand = Object.freeze({
  AUDIT: 'audit',
  EMIT: 'emit',
});

function escapeXml(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;');
}

/**
 * Generate a GEO-compliant `llms.txt` Markdown index.
 */
export function generateLlmsTxt({ title, summary, sections = [] }) {
  if (!title || !String(title).trim()) {
    throw new Error('llms.txt title is required');
  }
  if (!summary || !String(summary).trim()) {
    throw new Error('llms.txt summary is required');
  }
  const lines = [`# ${String(title).trim()}`, '', `> ${String(summary).trim()}`];
  for (const section of sections) {
    lines.push('', `## ${String(section.heading).trim()}`, '');
    for (const item of section.links ?? []) {
      if (!isValidHttpUrl(item.url)) {
        throw new Error(`Invalid link URL in llms.txt: ${item.url}`);
      }
      const suffix = item.note ? `: ${String(item.note).trim()}` : '';
      lines.push(`- [${String(item.title).trim()}](${item.url})${suffix}`);
    }
  }
  lines.push('');
  return lines.join('\n');
}

/**
 * Validate `llms.txt` structure (`# H1`, `> blockquote summary`, and valid Markdown links).
 */
export function validateLlmsTxt(content) {
  const errors = [];
  const lines = String(content ?? '').split(/\r?\n/);
  const nonEmpty = lines.map((l) => l.trim()).filter(Boolean);
  if (nonEmpty.length === 0 || !nonEmpty[0].startsWith('# ')) {
    errors.push('llms.txt must start with a top-level "# Title" heading');
  }
  if (!nonEmpty.some((l) => l.startsWith('> '))) {
    errors.push('llms.txt must include a "> Summary" blockquote');
  }
  const linkRe = /^-\s+\[([^\]]+)\]\(([^)]+)\)/;
  let linkCount = 0;
  lines.forEach((rawLine, idx) => {
    const trimmed = rawLine.trim();
    if (trimmed.startsWith('- ')) {
      const match = linkRe.exec(trimmed);
      if (!match) {
        errors.push(`llms.txt:${idx + 1}: malformed Markdown link bullet`);
      } else if (!isValidHttpUrl(match[2])) {
        errors.push(`llms.txt:${idx + 1}: link URL must be absolute HTTP/HTTPS (${match[2]})`);
      } else {
        linkCount += 1;
      }
    }
  });
  if (linkCount === 0) {
    errors.push('llms.txt must list at least one canonical link');
  }
  return errors;
}

/**
 * Format a sitemap `<lastmod>`: a `Date` becomes a W3C datetime in UTC with
 * second precision; any other value is emitted as given.
 * @param {string | Date} value
 * @returns {string}
 */
function formatLastmod(value) {
  if (!(value instanceof Date)) {
    return value;
  }
  if (Number.isNaN(value.getTime())) {
    throw new Error('Invalid sitemap lastmod Date');
  }
  return value.toISOString().replace(/\.\d{3}Z$/, 'Z');
}

/**
 * @param {import('./hreflang.mjs').Alternate} alternate
 * @returns {string}
 */
function sitemapAlternateLink({ hreflang, href }) {
  if (hreflang !== X_DEFAULT && !isHreflangLocale(hreflang)) {
    throw new Error(`Invalid sitemap alternate hreflang: ${hreflang}`);
  }
  if (!isValidHttpUrl(href)) {
    throw new Error(`Invalid sitemap alternate href: ${href}`);
  }
  return `    <xhtml:link rel="alternate" hreflang="${escapeXml(hreflang)}" href="${escapeXml(href)}"/>`;
}

/**
 * @typedef {object} SitemapEntry
 * @property {string} [path] Path joined to `baseUrl` when `url` is absent.
 * @property {string} [url] Absolute http(s) URL; takes precedence over `path`.
 * @property {string | Date} [lastmod] Real last-modified time of the page content.
 * @property {import('./hreflang.mjs').Alternate[]} [alternates] Emitted as
 *   `<xhtml:link rel="alternate">`, e.g. the result of `buildAlternates`.
 */

/**
 * Generate a standard `sitemap.xml` document. Entries may be path strings or
 * `SitemapEntry` objects; the `xhtml` namespace is declared only when some
 * entry has alternates.
 * @param {string} baseUrl
 * @param {Array<string | SitemapEntry>} [entries]
 * @returns {string}
 */
export function generateSitemapXml(baseUrl, entries = []) {
  if (!isValidHttpUrl(baseUrl)) {
    throw new Error(`Invalid baseUrl: ${baseUrl}`);
  }
  const root = baseUrl.replace(/\/+$/, '');
  const items = Array.from(entries, (entry) => (typeof entry === 'string' ? { path: entry } : entry));
  const hasAlternates = items.some((item) => Boolean(item.alternates?.length));
  const xhtmlNamespace = hasAlternates ? ` xmlns:xhtml="${XHTML_NAMESPACE}"` : '';
  const lines = [
    '<?xml version="1.0" encoding="UTF-8"?>',
    `<urlset xmlns="${SITEMAP_NAMESPACE}"${xhtmlNamespace}>`,
  ];
  for (const item of items) {
    const loc = item.url
      ? item.url
      : `${root}${item.path.startsWith('/') ? item.path : `/${item.path}`}`;
    if (!isValidHttpUrl(loc)) {
      throw new Error(`Invalid sitemap entry URL: ${loc}`);
    }
    lines.push('  <url>');
    lines.push(`    <loc>${escapeXml(loc)}</loc>`);
    if (item.lastmod) {
      lines.push(`    <lastmod>${escapeXml(formatLastmod(item.lastmod))}</lastmod>`);
    }
    for (const alternate of item.alternates ?? []) {
      lines.push(sitemapAlternateLink(alternate));
    }
    lines.push('  </url>');
  }
  lines.push('</urlset>', '');
  return lines.join('\n');
}

/**
 * Validate `sitemap.xml` namespace, `<loc>` URLs, and optional ISO-8601 `<lastmod>`.
 */
export function validateSitemapXml(xml) {
  const errors = [];
  const text = String(xml ?? '');
  if (!text.includes(SITEMAP_NAMESPACE)) {
    errors.push('sitemap.xml is missing the standard sitemaps.org 0.9 XML namespace');
  }
  const locs = [...text.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1].trim());
  if (locs.length === 0) {
    errors.push('sitemap.xml contains zero <loc> entries');
  }
  for (const loc of locs) {
    if (!isValidHttpUrl(loc)) {
      errors.push(`sitemap.xml contains invalid <loc> URL: ${loc}`);
    }
  }
  for (const m of text.matchAll(/<lastmod>([^<]+)<\/lastmod>/g)) {
    const val = m[1].trim();
    if (!/^\d{4}-\d{2}-\d{2}(?:T\d{2}:\d{2}:\d{2}(?:Z|[+-]\d{2}:\d{2}))?$/.test(val)) {
      errors.push(`sitemap.xml contains invalid ISO-8601 <lastmod>: ${val}`);
    }
  }
  return errors;
}

/**
 * Generate `robots.txt` with `User-agent`, `Allow`/`Disallow`, and `Sitemap`.
 */
export function generateRobotsTxt({
  userAgent = '*',
  allow = ['/'],
  disallow = [],
  sitemapUrl,
}) {
  if (!sitemapUrl || !isValidHttpUrl(sitemapUrl)) {
    throw new Error('robots.txt requires a valid absolute sitemapUrl');
  }
  const lines = [`User-agent: ${userAgent}`];
  for (const rule of allow) {
    lines.push(`Allow: ${rule}`);
  }
  for (const rule of disallow) {
    lines.push(`Disallow: ${rule}`);
  }
  lines.push('', `Sitemap: ${sitemapUrl}`, '');
  return lines.join('\n');
}

/**
 * Validate `robots.txt` directives.
 */
export function validateRobotsTxt(content) {
  const errors = [];
  const lines = String(content ?? '')
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith('#'));

  if (!lines.some((l) => /^User-agent:\s*\S+/i.test(l))) {
    errors.push('robots.txt is missing a User-agent directive');
  }
  const sitemapLine = lines.find((l) => /^Sitemap:\s*/i.test(l));
  if (!sitemapLine) {
    errors.push('robots.txt is missing a Sitemap directive');
  } else {
    const url = sitemapLine.replace(/^Sitemap:\s*/i, '').trim();
    if (!isValidHttpUrl(url)) {
      errors.push(`robots.txt Sitemap URL is invalid: ${url}`);
    }
  }
  return errors;
}

/**
 * Generate a `.well-known/mcp.json` server discovery manifest.
 */
export function generateWellKnownMcp({
  name,
  endpoint,
  transport = 'streamable-http',
  oauthProtectedResource,
  mcpVersion = '2025-06-18',
}) {
  if (!name || !String(name).trim()) {
    throw new Error('MCP manifest name is required');
  }
  if (!isValidHttpUrl(endpoint)) {
    throw new Error(`Invalid MCP endpoint URL: ${endpoint}`);
  }
  const doc = {
    mcpVersion,
    name: String(name).trim(),
    transport,
    endpoint,
  };
  if (oauthProtectedResource) {
    if (!isValidHttpUrl(oauthProtectedResource)) {
      throw new Error(`Invalid oauthProtectedResource URL: ${oauthProtectedResource}`);
    }
    doc.authentication = {
      type: 'oauth2',
      resourceMetadata: oauthProtectedResource,
    };
  }
  return `${JSON.stringify(doc, null, 2)}\n`;
}

/**
 * Validate `.well-known/mcp.json` payload.
 */
export function validateWellKnownMcp(rawJson) {
  const errors = [];
  let parsed;
  try {
    parsed = typeof rawJson === 'string' ? JSON.parse(rawJson) : rawJson;
  } catch (err) {
    return [`.well-known/mcp.json is not valid JSON: ${err.message}`];
  }
  if (!parsed || typeof parsed !== 'object') {
    return ['.well-known/mcp.json root must be a JSON object'];
  }
  if (!parsed.name || typeof parsed.name !== 'string') {
    errors.push('.well-known/mcp.json missing string "name"');
  }
  if (!parsed.endpoint || !isValidHttpUrl(parsed.endpoint)) {
    errors.push('.well-known/mcp.json missing valid HTTP/HTTPS "endpoint"');
  }
  if (!parsed.mcpVersion || typeof parsed.mcpVersion !== 'string') {
    errors.push('.well-known/mcp.json missing string "mcpVersion"');
  }
  if (
    parsed.authentication?.resourceMetadata &&
    !isValidHttpUrl(parsed.authentication.resourceMetadata)
  ) {
    errors.push('.well-known/mcp.json authentication.resourceMetadata must be a valid URL');
  }
  return errors;
}

function countNewlines(text) {
  let count = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) {
      count += 1;
    }
  }
  return count;
}

function isAsciiWhitespace(ch) {
  return ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r' || ch === '\f';
}

function isAsciiAlpha(ch) {
  const code = ch.charCodeAt(0);
  return (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
}

function isTagNameChar(ch) {
  const code = ch.charCodeAt(0);
  return isAsciiAlpha(ch) || (code >= 48 && code <= 57) || ch === ':' || ch === '-';
}

function isAttrNameChar(ch) {
  return isTagNameChar(ch) || ch === '_' || ch === '.';
}

function readTagAttributes(source, startPos) {
  const attrs = [];
  let pos = startPos;
  let selfClosing = false;

  while (pos < source.length) {
    while (pos < source.length && isAsciiWhitespace(source[pos])) {
      pos += 1;
    }
    if (pos >= source.length) {
      break;
    }
    if (source[pos] === '>') {
      pos += 1;
      break;
    }
    if (source[pos] === '/' && source[pos + 1] === '>') {
      selfClosing = true;
      pos += 2;
      break;
    }
    if (!isAttrNameChar(source[pos])) {
      pos += 1;
      continue;
    }

    const nameStart = pos;
    while (pos < source.length && isAttrNameChar(source[pos])) {
      pos += 1;
    }
    const name = source.slice(nameStart, pos).toLowerCase();

    while (pos < source.length && isAsciiWhitespace(source[pos])) {
      pos += 1;
    }

    let value = '';
    if (source[pos] === '=') {
      pos += 1;
      while (pos < source.length && isAsciiWhitespace(source[pos])) {
        pos += 1;
      }
      const quote = source[pos];
      if (quote === '"' || quote === "'") {
        pos += 1;
        const valStart = pos;
        while (pos < source.length && source[pos] !== quote) {
          pos += 1;
        }
        value = source.slice(valStart, pos);
        if (pos < source.length) {
          pos += 1;
        }
      } else {
        const valStart = pos;
        while (pos < source.length && !isAsciiWhitespace(source[pos]) && source[pos] !== '>') {
          pos += 1;
        }
        value = source.slice(valStart, pos);
      }
    }
    attrs.push({ name, value });
  }

  return { attrs, nextPos: pos, selfClosing };
}

function tokenizeHtmlOpeningTags(source) {
  const tags = [];
  let pos = 0;
  let line = 1;

  while (pos < source.length) {
    const lt = source.indexOf('<', pos);
    if (lt === -1) {
      break;
    }
    line += countNewlines(source.slice(pos, lt));
    pos = lt;

    if (source.startsWith('<!--', pos)) {
      const endComment = source.indexOf('-->', pos + 4);
      const nextPos = endComment === -1 ? source.length : endComment + 3;
      line += countNewlines(source.slice(pos, nextPos));
      pos = nextPos;
      continue;
    }

    const nextCh = source[pos + 1];
    if (!nextCh || !isAsciiAlpha(nextCh)) {
      pos += 1;
      continue;
    }

    const tagLine = line;
    let nameEnd = pos + 2;
    while (nameEnd < source.length && isTagNameChar(source[nameEnd])) {
      nameEnd += 1;
    }
    const tagName = source.slice(pos + 1, nameEnd).toLowerCase();
    const parsed = readTagAttributes(source, nameEnd);
    line += countNewlines(source.slice(pos, parsed.nextPos));
    pos = parsed.nextPos;

    let scriptBody = null;
    if (tagName === 'script' && !parsed.selfClosing) {
      const lowerRest = source.slice(pos).toLowerCase();
      const closeMatch = /<\/script\b[^>]*>/.exec(lowerRest);
      if (closeMatch) {
        scriptBody = source.slice(pos, pos + closeMatch.index);
        const endPos = pos + closeMatch.index + closeMatch[0].length;
        line += countNewlines(source.slice(pos, endPos));
        pos = endPos;
      } else {
        scriptBody = source.slice(pos);
        line += countNewlines(scriptBody);
        pos = source.length;
      }
    }

    tags.push({ tagName, line: tagLine, attrs: parsed.attrs, scriptBody });
  }

  return tags;
}

/**
 * Statically lint HTML for strict CSP compliance:
 * - Uses a quote-aware state-machine HTML tokenizer (immune to `>`/`<` inside quoted attributes)
 * - Forbids inline `<script>` elements lacking `src` (except valid `application/ld+json` when `allowJsonLd` is true)
 * - Forbids inline `on*` DOM event handler attributes (`onclick`, `onload`, `onerror`, ...)
 * - Forbids `javascript:`, `vbscript:`, and `data:text/html` URIs
 */
export function lintHtmlCsp(html, { allowJsonLd = true } = {}) {
  const violations = [];
  const source = String(html ?? '');
  const urlAttrs = new Set(['href', 'src', 'action', 'formaction', 'xlink:href', 'poster']);

  for (const token of tokenizeHtmlOpeningTags(source)) {
    const { tagName, line, attrs, scriptBody } = token;
    if (tagName === 'script' && scriptBody !== null) {
      const attrMap = new Map(attrs.map((a) => [a.name, a.value]));
      const src = (attrMap.get('src') ?? '').trim();
      const type = (attrMap.get('type') ?? '').trim().toLowerCase();

      if (!src) {
        if (allowJsonLd && type === 'application/ld+json') {
          try {
            JSON.parse(scriptBody);
          } catch {
            violations.push({
              line,
              rule: CspRule.INVALID_JSON_LD,
              message: 'Inline <script type="application/ld+json"> contains malformed JSON',
            });
          }
        } else {
          violations.push({
            line,
            rule: CspRule.NO_INLINE_SCRIPT,
            message: 'Inline <script> without external src violates strict script-src CSP',
          });
        }
      } else if (scriptBody.trim().length > 0) {
        violations.push({
          line,
          rule: CspRule.NO_HYBRID_SCRIPT,
          message: '<script src="..."> must not also contain inline script body',
        });
      }
    }

    for (const { name, value } of attrs) {
      if (name.startsWith('on') && name.length > 2) {
        violations.push({
          line,
          rule: CspRule.NO_INLINE_EVENT_HANDLER,
          message: `Inline event handler attribute "${name}" violates strict CSP`,
        });
      }
      if (name === 'srcdoc') {
        violations.push({
          line,
          rule: CspRule.NO_IFRAME_SRCDOC,
          message: 'Attribute "srcdoc" embeds inline HTML and violates strict CSP',
        });
      }
      if (urlAttrs.has(name)) {
        const normalized = value.replace(/[\s\u0000-\u001f]+/g, '').toLowerCase();
        if (
          normalized.startsWith('javascript:') ||
          normalized.startsWith('vbscript:') ||
          normalized.startsWith('data:text/html')
        ) {
          violations.push({
            line,
            rule: CspRule.NO_DANGEROUS_URI,
            message: `Dangerous URI scheme in ${name}="${value}"`,
          });
        }
      }
    }
  }

  return violations;
}

function walkFiles(dir) {
  const results = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'node_modules' || entry.name === '.git') continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...walkFiles(full));
    } else if (entry.isFile()) {
      results.push(full);
    }
  }
  return results.sort();
}

export const DEFAULT_PERF_BUDGET = Object.freeze({
  maxTotalBytes: 2 * 1024 * 1024,
  maxByExtension: Object.freeze({
    '.html': 128 * 1024,
    '.css': 100 * 1024,
    '.js': 250 * 1024,
    '.mjs': 250 * 1024,
    '.svg': 150 * 1024,
    '.webp': 350 * 1024,
    '.png': 350 * 1024,
    '.jpg': 350 * 1024,
  }),
});

/**
 * Audit static asset sizes in `rootDir` against byte budgets.
 */
export function checkPerfBudget(rootDir, budget = {}) {
  const maxTotalBytes = budget.maxTotalBytes ?? DEFAULT_PERF_BUDGET.maxTotalBytes;
  const maxByExtension = {
    ...DEFAULT_PERF_BUDGET.maxByExtension,
    ...(budget.maxByExtension ?? {}),
  };

  const files = walkFiles(rootDir);
  let totalBytes = 0;
  const violations = [];

  for (const filePath of files) {
    const size = statSync(filePath).size;
    totalBytes += size;
    const rel = relative(rootDir, filePath);
    const ext = extname(filePath).toLowerCase();
    const limit = maxByExtension[ext];
    if (typeof limit === 'number' && size > limit) {
      violations.push({
        file: rel,
        size,
        limit,
        message: `${rel} (${size} B) exceeds ${ext} budget of ${limit} B`,
      });
    }
  }

  if (totalBytes > maxTotalBytes) {
    violations.push({
      file: '.',
      size: totalBytes,
      limit: maxTotalBytes,
      message: `Total bundle size (${totalBytes} B) exceeds budget of ${maxTotalBytes} B`,
    });
  }

  return {
    ok: violations.length === 0,
    totalFiles: files.length,
    totalBytes,
    violations,
  };
}

/**
 * Audit a built static directory for GEO/SEO files, optional `.well-known/mcp.json`,
 * strict CSP HTML compliance across all `.html` files, and asset performance budgets.
 */
export function auditStaticSite(rootDir, { budget = {}, requireMcpManifest = false } = {}) {
  const errors = [];

  const llmsPath = join(rootDir, DiscoveryFile.LLMS_TXT);
  if (!existsSync(llmsPath)) {
    errors.push(`missing ${DiscoveryFile.LLMS_TXT}`);
  } else {
    errors.push(...validateLlmsTxt(readFileSync(llmsPath, 'utf8')));
  }

  const sitemapPath = join(rootDir, DiscoveryFile.SITEMAP_XML);
  if (!existsSync(sitemapPath)) {
    errors.push(`missing ${DiscoveryFile.SITEMAP_XML}`);
  } else {
    errors.push(...validateSitemapXml(readFileSync(sitemapPath, 'utf8')));
  }

  const robotsPath = join(rootDir, DiscoveryFile.ROBOTS_TXT);
  if (!existsSync(robotsPath)) {
    errors.push(`missing ${DiscoveryFile.ROBOTS_TXT}`);
  } else {
    errors.push(...validateRobotsTxt(readFileSync(robotsPath, 'utf8')));
  }

  const mcpPath = join(rootDir, '.well-known', 'mcp.json');
  if (existsSync(mcpPath)) {
    errors.push(...validateWellKnownMcp(readFileSync(mcpPath, 'utf8')));
  } else if (requireMcpManifest) {
    errors.push(`missing ${DiscoveryFile.MCP_JSON}`);
  }

  for (const filePath of walkFiles(rootDir)) {
    if (extname(filePath).toLowerCase() === '.html') {
      const rel = relative(rootDir, filePath);
      for (const v of lintHtmlCsp(readFileSync(filePath, 'utf8'))) {
        errors.push(`${rel}:${v.line} [${v.rule}] ${v.message}`);
      }
    }
  }

  const perf = checkPerfBudget(rootDir, budget);
  for (const v of perf.violations) {
    errors.push(`[perf-budget] ${v.message}`);
  }

  return {
    ok: errors.length === 0,
    errors,
    totalBytes: perf.totalBytes,
  };
}
