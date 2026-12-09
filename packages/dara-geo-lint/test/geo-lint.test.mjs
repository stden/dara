import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  auditStaticSite,
  checkPerfBudget,
  generateLlmsTxt,
  generateRobotsTxt,
  generateSitemapXml,
  generateWellKnownMcp,
  lintHtmlCsp,
  validateLlmsTxt,
  validateRobotsTxt,
  validateSitemapXml,
  validateWellKnownMcp,
} from '../src/index.mjs';

test('generators and validators handle llms.txt, sitemap.xml, robots.txt, and .well-known/mcp.json', () => {
  const llms = generateLlmsTxt({
    title: 'Acme Cloud Docs',
    summary: 'Synthetic platform documentation and Remote MCP reference.',
    sections: [
      {
        heading: 'Core Guides',
        links: [
          {
            title: 'Getting Started',
            url: 'https://acme.example.com/docs/getting-started',
            note: 'Quickstart for Alice and Bob',
          },
        ],
      },
    ],
  });
  assert.deepEqual(validateLlmsTxt(llms), []);
  assert.ok(validateLlmsTxt('Missing heading').length > 0);

  const sitemap = generateSitemapXml('https://acme.example.com', [
    { path: '/', lastmod: '2026-12-09' },
    { path: '/docs/getting-started', lastmod: '2026-12-09' },
  ]);
  assert.deepEqual(validateSitemapXml(sitemap), []);
  assert.ok(validateSitemapXml('<urlset></urlset>').length > 0);

  const robots = generateRobotsTxt({
    sitemapUrl: 'https://acme.example.com/sitemap.xml',
    disallow: ['/internal/'],
  });
  assert.deepEqual(validateRobotsTxt(robots), []);

  const mcp = generateWellKnownMcp({
    name: 'Acme Workspace MCP',
    endpoint: 'https://acme.example.com/mcp',
    oauthProtectedResource: 'https://acme.example.com/.well-known/oauth-protected-resource/mcp',
  });
  assert.deepEqual(validateWellKnownMcp(mcp), []);
});

test('lintHtmlCsp permits external scripts and JSON-LD while rejecting inline scripts, on* handlers, and javascript: URIs', () => {
  const cleanHtml = `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8">
    <title>Acme Portal</title>
    <script type="application/ld+json">{"@context":"https://schema.org","@type":"Organization","name":"Acme Corp"}</script>
    <script src="/assets/main.js" defer></script>
  </head>
  <body>
    <a href="https://acme.example.com/docs">Documentation</a>
  </body>
</html>`;
  assert.deepEqual(lintHtmlCsp(cleanHtml), []);

  const unsafeHtml = `<!doctype html>
<html>
  <body>
    <button onclick="doEvil()">Click</button>
    <a href="javascript:alert(1)">Link</a>
    <script>window.secret = 1;</script>
  </body>
</html>`;
  const issues = lintHtmlCsp(unsafeHtml);
  const rules = new Set(issues.map((i) => i.rule));
  assert.ok(rules.has('no-inline-event-handler'));
  assert.ok(rules.has('no-dangerous-uri'));
  assert.ok(rules.has('no-inline-script'));
});

test('auditStaticSite, checkPerfBudget, and CLI enforce full site compliance', () => {
  const dir = mkdtempSync(join(tmpdir(), 'dara-geo-lint-'));
  try {
    mkdirSync(join(dir, 'assets'), { recursive: true });
    mkdirSync(join(dir, '.well-known'), { recursive: true });

    writeFileSync(
      join(dir, 'index.html'),
      '<!doctype html><html lang="en"><head><script src="/assets/app.js" defer></script></head><body><h1>Acme</h1></body></html>'
    );
    writeFileSync(join(dir, 'assets', 'app.js'), 'console.log("acme");\n');
    writeFileSync(
      join(dir, 'llms.txt'),
      generateLlmsTxt({
        title: 'Acme',
        summary: 'Acme developer site',
        sections: [
          {
            heading: 'Docs',
            links: [{ title: 'Home', url: 'https://acme.example.com/' }],
          },
        ],
      })
    );
    writeFileSync(
      join(dir, 'sitemap.xml'),
      generateSitemapXml('https://acme.example.com', ['/'])
    );
    writeFileSync(
      join(dir, 'robots.txt'),
      generateRobotsTxt({ sitemapUrl: 'https://acme.example.com/sitemap.xml' })
    );
    writeFileSync(
      join(dir, '.well-known', 'mcp.json'),
      generateWellKnownMcp({
        name: 'Acme MCP',
        endpoint: 'https://acme.example.com/mcp',
      })
    );

    const report = auditStaticSite(dir, { requireMcpManifest: true });
    assert.equal(report.ok, true);

    // Budget violation when JS ceiling is set to 5 bytes
    const tight = checkPerfBudget(dir, { maxByExtension: { '.js': 5 } });
    assert.equal(tight.ok, false);
    assert.equal(tight.violations.length, 1);

    // Exercise CLI binary
    const cliPath = fileURLToPath(new URL('../bin/dara-geo-lint.mjs', import.meta.url));
    const stdout = execFileSync(process.execPath, [cliPath, 'audit', dir, '--require-mcp'], {
      encoding: 'utf8',
    });
    assert.match(stdout, /^OK: audited/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
