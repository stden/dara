import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

import { auditStaticSite } from '../src/index.mjs';
import { runCli } from '../src/cli.mjs';

test('BDD: Site operator emits GEO discovery files and passes strict CSP and perf-budget audit', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'dara-geo-bdd-'));
  const siteDir = join(dir, 'public');
  const specPath = join(dir, 'site.json');
  const logs = [];
  const errors = [];
  const io = {
    log: (m) => logs.push(m),
    error: (m) => errors.push(m),
  };

  try {
    await t.test('Given a synthetic Acme documentation spec with Remote MCP endpoint', () => {
      mkdirSync(join(siteDir, 'assets'), { recursive: true });
      writeFileSync(
        specPath,
        JSON.stringify({
          baseUrl: 'https://acme.example.com',
          routes: ['/', '/docs/mcp'],
          llms: {
            title: 'Acme Docs',
            summary: 'Synthetic documentation bundle.',
            sections: [
              {
                heading: 'Guides',
                links: [{ title: 'MCP', url: 'https://acme.example.com/docs/mcp' }],
              },
            ],
          },
          mcp: {
            name: 'Acme MCP Server',
            endpoint: 'https://acme.example.com/mcp',
          },
        })
      );
      writeFileSync(
        join(siteDir, 'index.html'),
        '<!doctype html><html><head><script src="/assets/app.js"></script></head><body><h1>Acme</h1></body></html>'
      );
      writeFileSync(join(siteDir, 'assets', 'app.js'), 'export const ok = true;\n');
    });

    await t.test('When the operator runs emit followed by strict audit', () => {
      assert.equal(runCli(['emit', specPath, siteDir], io), 0);
      assert.equal(runCli(['audit', siteDir, '--require-mcp'], io), 0);
    });

    await t.test('Then auditStaticSite reports zero errors and positive totalBytes', () => {
      const report = auditStaticSite(siteDir, { requireMcpManifest: true });
      assert.equal(report.ok, true);
      assert.deepEqual(report.errors, []);
      assert.ok(report.totalBytes > 0);
      assert.equal(errors.length, 0);
    });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
