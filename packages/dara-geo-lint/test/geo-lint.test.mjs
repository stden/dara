import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  CliCommand,
  CspRule,
  DiscoveryFile,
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
import { runCli } from '../src/cli.mjs';

test('frozen enums and generators/validators cover valid and error inputs', () => {
  assert.equal(CspRule.NO_INLINE_SCRIPT, 'no-inline-script');
  assert.equal(DiscoveryFile.MCP_JSON, '.well-known/mcp.json');
  assert.equal(CliCommand.AUDIT, 'audit');

  assert.throws(() => generateLlmsTxt({ title: '', summary: 'ok' }), /title/);
  assert.throws(() => generateLlmsTxt({ title: 'Acme', summary: '   ' }), /summary/);
  assert.throws(
    () =>
      generateLlmsTxt({
        title: 'Acme',
        summary: 'Docs',
        sections: [{ heading: 'Bad', links: [{ title: 'X', url: 'ftp://example.com' }] }],
      }),
    /Invalid link URL/
  );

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
          {
            title: 'API Reference',
            url: 'https://acme.example.com/docs/api',
          },
        ],
      },
    ],
  });
  assert.deepEqual(validateLlmsTxt(llms), []);
  assert.equal(validateLlmsTxt('').length, 3);
  assert.equal(
    validateLlmsTxt('# Title\n> Summary\n- malformed bullet\n- [Bad](javascript:x)').length,
    3
  );

  assert.throws(() => generateSitemapXml('not-a-url', []), /Invalid baseUrl/);
  assert.throws(
    () => generateSitemapXml('https://acme.example.com', [{ url: 'mailto:a@example.com' }]),
    /Invalid sitemap entry URL/
  );

  const sitemap = generateSitemapXml('https://acme.example.com/', [
    'relative-page',
    { path: '/', lastmod: '2026-12-09' },
    { url: 'https://acme.example.com/docs/getting-started', lastmod: '2026-12-09T10:00:00Z' },
  ]);
  assert.deepEqual(validateSitemapXml(sitemap), []);
  assert.ok(validateSitemapXml('<urlset></urlset>').length > 0);
  const badSitemap =
    '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>ftp://x</loc><lastmod>yesterday</lastmod></url></urlset>';
  assert.equal(validateSitemapXml(badSitemap).length, 2);

  assert.throws(() => generateRobotsTxt({ sitemapUrl: 'bad-url' }), /sitemapUrl/);
  const robots = generateRobotsTxt({
    sitemapUrl: 'https://acme.example.com/sitemap.xml',
    disallow: ['/internal/'],
  });
  assert.deepEqual(validateRobotsTxt(robots), []);
  assert.equal(validateRobotsTxt('').length, 2);
  assert.equal(validateRobotsTxt('User-agent: *\nSitemap: not-valid').length, 1);

  assert.throws(() => generateWellKnownMcp({ name: '', endpoint: 'https://acme.example.com/mcp' }));
  assert.throws(() => generateWellKnownMcp({ name: 'Acme', endpoint: 'invalid' }));
  assert.throws(() =>
    generateWellKnownMcp({
      name: 'Acme',
      endpoint: 'https://acme.example.com/mcp',
      oauthProtectedResource: 'not-url',
    })
  );

  const mcp = generateWellKnownMcp({
    name: 'Acme Workspace MCP',
    endpoint: 'https://acme.example.com/mcp',
    oauthProtectedResource: 'https://acme.example.com/.well-known/oauth-protected-resource/mcp',
  });
  assert.deepEqual(validateWellKnownMcp(mcp), []);
  assert.equal(validateWellKnownMcp('{bad').length, 1);
  assert.equal(validateWellKnownMcp(null).length, 1);
  assert.equal(
    validateWellKnownMcp({
      name: 123,
      endpoint: 'bad',
      mcpVersion: 1,
      authentication: { resourceMetadata: 'bad' },
    }).length,
    4
  );
});

test('lintHtmlCsp covers comments, JSON-LD, hybrid scripts, srcdoc, attribute styles, and URIs', () => {
  const cleanHtml = `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8">
    <!-- <script>ignored inside html comment</script> -->
    <title>Acme Portal</title>
    <script type="application/ld+json">{"@context":"https://schema.org","@type":"Organization","name":"Acme Corp"}</script>
    <script src='/assets/main.js' defer></script>
  </head>
  <body>
    <a href=https://acme.example.com/docs>Documentation</a>
  </body>
</html>`;
  assert.deepEqual(lintHtmlCsp(cleanHtml), []);

  const unsafeHtml = `<!doctype html>
<html>
  <body>
    <button onclick="doEvil()">Click</button>
    <iframe srcdoc="inline html"></iframe>
    <a href="javascript:alert(1)">JS</a>
    <a href="vbscript:msgbox(1)">VB</a>
    <a href="data:text/html,<script>1</script>">Data</a>
    <script type="application/ld+json">{bad json</script>
    <script src="/a.js">console.log('hybrid')</script>
    <script>window.secret = 1;</script>
  </body>
</html>`;
  const issues = lintHtmlCsp(unsafeHtml);
  const rules = new Set(issues.map((i) => i.rule));
  assert.ok(rules.has(CspRule.NO_INLINE_EVENT_HANDLER));
  assert.ok(rules.has(CspRule.NO_IFRAME_SRCDOC));
  assert.ok(rules.has(CspRule.NO_DANGEROUS_URI));
  assert.ok(rules.has(CspRule.INVALID_JSON_LD));
  assert.ok(rules.has(CspRule.NO_HYBRID_SCRIPT));
  assert.ok(rules.has(CspRule.NO_INLINE_SCRIPT));

  // allowJsonLd: false rejects even valid JSON-LD inline script
  const jsonLdRejected = lintHtmlCsp(
    '<script type="application/ld+json">{"ok":true}</script>',
    { allowJsonLd: false }
  );
  assert.equal(jsonLdRejected[0].rule, CspRule.NO_INLINE_SCRIPT);
  assert.deepEqual(lintHtmlCsp(null), []);

  // State-machine HTML tokenizer catches handlers hidden after `>`/`<` in quoted attributes and handles edge syntax
  const quotedAngleBypass = lintHtmlCsp(
    '<!-- trailing comment\nwith line -->' +
      '<p>math: 2 < 5</p>' +
      '<button disabled title="1 > 0" onclick="alert(1)">Click</button>' +
      "<a data-expr='a < b' href='javascript:void(0)'>Go</a>" +
      '<input data-flag = unquoted_val / >' +
      '<img src="/ok.png" />' +
      '<script src="/ext.js" />'
  );
  assert.ok(quotedAngleBypass.some((v) => v.rule === CspRule.NO_INLINE_EVENT_HANDLER));
  assert.ok(quotedAngleBypass.some((v) => v.rule === CspRule.NO_DANGEROUS_URI));

  // Unclosed tag/quote/script/comment inputs must not hang and still catch inline script
  assert.equal(lintHtmlCsp('<div id="unclosed')[0], undefined);
  assert.equal(lintHtmlCsp('<div data-x=val')[0], undefined);
  assert.deepEqual(lintHtmlCsp('<!-- unclosed comment'), []);
  assert.equal(lintHtmlCsp('<script>bad()')[0].rule, CspRule.NO_INLINE_SCRIPT);
  assert.deepEqual(lintHtmlCsp('<div'), []);
  assert.deepEqual(lintHtmlCsp('<div '), []);
  assert.deepEqual(lintHtmlCsp('<div !!>'), []);
});

test('auditStaticSite, checkPerfBudget, and runCli cover success, missing files, budget limits, and CLI paths', () => {
  const dir = mkdtempSync(join(tmpdir(), 'dara-geo-lint-'));
  try {
    // Missing required discovery files fails cleanly
    const emptyReport = auditStaticSite(dir, { requireMcpManifest: true });
    assert.equal(emptyReport.ok, false);
    assert.equal(emptyReport.errors.length, 4);

    // Non-strict missing mcp without error when requireMcpManifest is false
    assert.equal(auditStaticSite(dir).errors.length, 3);

    // Invalid JSON/HTML/CSP inside directory + node_modules ignored + oversized total budget
    mkdirSync(join(dir, 'node_modules', 'ignored'), { recursive: true });
    writeFileSync(join(dir, 'node_modules', 'ignored', 'skip.html'), '<script>bad</script>');
    mkdirSync(join(dir, 'assets'), { recursive: true });

    const specPath = join(dir, 'site-spec.json');
    writeFileSync(
      specPath,
      JSON.stringify({
        baseUrl: 'https://acme.example.com/',
        llms: {
          title: 'Acme',
          summary: 'Acme developer site',
          sections: [
            {
              heading: 'Docs',
              links: [{ title: 'Home', url: 'https://acme.example.com/' }],
            },
          ],
        },
        mcp: {
          name: 'Acme MCP',
          endpoint: 'https://acme.example.com/mcp',
        },
      })
    );

    const outDir = join(dir, 'dist');
    const logs = [];
    const errors = [];
    const io = {
      log: (m) => logs.push(m),
      error: (m) => errors.push(m),
    };

    assert.equal(runCli(['emit', specPath, outDir], io), 0);
    assert.match(logs.at(-1), /^OK: emitted/);

    // Also test emit without `mcp` section and default routes
    const specNoMcp = join(dir, 'spec-no-mcp.json');
    writeFileSync(
      specNoMcp,
      JSON.stringify({
        baseUrl: 'https://acme.example.com',
        llms: {
          title: 'Acme Minimal',
          summary: 'Summary',
          sections: [{ heading: 'D', links: [{ title: 'H', url: 'https://acme.example.com/' }] }],
        },
      })
    );
    assert.equal(runCli(['emit', specNoMcp, join(dir, 'dist-min')], io), 0);

    writeFileSync(
      join(outDir, 'index.html'),
      '<!doctype html><html lang="en"><head><script src="/assets/app.js" defer></script></head><body><script>inline()</script></body></html>'
    );
    mkdirSync(join(outDir, 'assets'), { recursive: true });
    writeFileSync(join(outDir, 'assets', 'app.js'), 'console.log("acme");\n');

    // Audit fails on inline script and tight perf budget via CLI
    assert.equal(
      runCli(['audit', outDir, '--require-mcp', '--max-total-bytes', '5', '--max-js-bytes', '5'], io),
      1
    );
    assert.ok(errors.some((e) => e.includes('no-inline-script')));
    assert.ok(errors.some((e) => e.includes('[perf-budget]')));

    // Fix HTML and re-audit cleanly via runCli and binary shim
    writeFileSync(
      join(outDir, 'index.html'),
      '<!doctype html><html lang="en"><head><script src="/assets/app.js" defer></script></head><body><h1>Acme</h1></body></html>'
    );
    assert.equal(runCli(['audit', outDir, '--require-mcp'], io), 0);
    assert.match(logs.at(-1), /^OK: audited/);

    const tightTotal = checkPerfBudget(outDir, { maxTotalBytes: 10 });
    assert.equal(tightTotal.ok, false);
    assert.ok(tightTotal.violations.some((v) => v.file === '.'));

    // Usage exit 1
    assert.equal(runCli(['unknown'], io), 1);

    // Exercise actual bin shim process
    const cliPath = fileURLToPath(new URL('../bin/dara-geo-lint.mjs', import.meta.url));
    const stdout = execFileSync(process.execPath, [cliPath, 'audit', outDir, '--require-mcp'], {
      encoding: 'utf8',
    });
    assert.match(stdout, /^OK: audited/);

    // Cover section.links ?? [], undefined validator inputs, missing required files, and walkFiles skips
    const noLinksLlms = generateLlmsTxt({
      title: 'Acme',
      summary: 'Summary',
      sections: [{ heading: 'Empty' }],
    });
    assert.match(noLinksLlms, /## Empty/);
    assert.ok(validateLlmsTxt(undefined).length > 0);
    assert.ok(validateSitemapXml(undefined).length > 0);
    assert.ok(validateRobotsTxt(undefined).length > 0);

    const emptyDir = mkdtempSync(join(tmpdir(), 'dara-geo-empty-'));
    try {
      mkdirSync(join(emptyDir, 'node_modules'), { recursive: true });
      writeFileSync(join(emptyDir, 'node_modules', 'skip.js'), 'x');
      mkdirSync(join(emptyDir, '.git'), { recursive: true });
      writeFileSync(join(emptyDir, '.git', 'HEAD'), 'ref: refs/heads/main\n');
      symlinkSync(join(outDir, 'index.html'), join(emptyDir, 'link.html'));

      const missingAudit = auditStaticSite(emptyDir, { requireMcpManifest: true });
      assert.equal(missingAudit.ok, false);
      assert.ok(missingAudit.errors.includes(`missing ${DiscoveryFile.LLMS_TXT}`));
      assert.ok(missingAudit.errors.includes(`missing ${DiscoveryFile.SITEMAP_XML}`));
      assert.ok(missingAudit.errors.includes(`missing ${DiscoveryFile.ROBOTS_TXT}`));
      assert.ok(missingAudit.errors.includes(`missing ${DiscoveryFile.MCP_JSON}`));
    } finally {
      rmSync(emptyDir, { recursive: true, force: true });
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
