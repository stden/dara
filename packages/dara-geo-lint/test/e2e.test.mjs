import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, extname, join, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const PACKAGE_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const BIN_PATH = join(PACKAGE_ROOT, 'bin', 'dara-geo-lint.mjs');

function runBin(args) {
  return spawnSync(process.execPath, [BIN_PATH, ...args], {
    encoding: 'utf8',
  });
}

function httpGetText(url) {
  return new Promise((resolvePromise, reject) => {
    const req = http.get(url, (res) => {
      res.setEncoding('utf8');
      let body = '';
      res.on('data', (chunk) => {
        body += chunk;
      });
      res.on('end', () => {
        resolvePromise({ status: res.statusCode, body });
      });
    });
    req.on('error', reject);
  });
}

const MIME_BY_EXT = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
  '.xml': 'application/xml; charset=utf-8',
};

test('E2E CLI emit -> live HTTP serving -> strict audit, CSP violation, and budget enforcement', async () => {
  const workDir = mkdtempSync(join(tmpdir(), 'dara-geo-e2e-'));
  try {
    const siteDir = join(workDir, 'site');
    const specPath = join(workDir, 'site-spec.json');
    mkdirSync(siteDir, { recursive: true });

    writeFileSync(
      specPath,
      JSON.stringify({
        baseUrl: 'https://docs.example.com',
        routes: ['/', '/pricing', '/mcp'],
        llms: {
          title: 'Acme Platform Docs',
          summary: 'API, OAuth 2.1, and Remote MCP endpoints.',
          sections: [
            {
              heading: 'Core Guides',
              links: [{ label: 'Quickstart', url: 'https://docs.example.com/' }],
            },
          ],
        },
        mcp: {
          name: 'acme-mcp',
          endpoint: 'https://api.example.test/mcp',
          capabilities: ['tools', 'resources'],
        },
      })
    );

    // 1. CLI emit generates llms.txt, sitemap.xml, robots.txt, .well-known/mcp.json
    const emitRes = runBin(['emit', specPath, siteDir]);
    assert.equal(emitRes.status, 0, emitRes.stderr);
    assert.ok(emitRes.stdout.includes('OK: emitted discovery files'));
    assert.ok(existsSync(join(siteDir, 'llms.txt')));
    assert.ok(existsSync(join(siteDir, 'sitemap.xml')));
    assert.ok(existsSync(join(siteDir, 'robots.txt')));
    assert.ok(existsSync(join(siteDir, '.well-known', 'mcp.json')));

    // 2. Write strict-CSP index.html and small external script, run CLI audit -> exit 0
    const cleanHtml =
      '<!doctype html><html><head><title>Acme Docs</title></head>' +
      '<body><h1>Acme</h1><script src="/app.js"></script></body></html>\n';
    writeFileSync(join(siteDir, 'index.html'), cleanHtml);
    writeFileSync(join(siteDir, 'app.js'), 'console.log("acme e2e");\n');

    const auditOk = runBin([
      'audit',
      siteDir,
      '--require-mcp',
      '--max-total-bytes',
      '65536',
      '--max-js-bytes',
      '4096',
    ]);
    assert.equal(auditOk.status, 0, auditOk.stderr);
    assert.ok(auditOk.stdout.includes('OK: audited'));

    // 3. Serve emitted site over live HTTP and verify all endpoints return 200
    const server = http.createServer((req, res) => {
      const urlPath = (req.url || '/').split('?')[0];
      const relPath = urlPath === '/' ? 'index.html' : urlPath.replace(/^\/+/, '');
      const fullPath = join(siteDir, relPath);
      if (!existsSync(fullPath)) {
        res.writeHead(404);
        res.end('not found');
        return;
      }
      const ext = extname(fullPath);
      res.writeHead(200, {
        'content-type': MIME_BY_EXT[ext] ?? 'application/octet-stream',
      });
      res.end(readFileSync(fullPath));
    });

    await new Promise((resolvePromise) => {
      server.listen(0, '127.0.0.1', resolvePromise);
    });
    const addr = server.address();
    assert.ok(addr && typeof addr === 'object');
    const baseUrl = `http://127.0.0.1:${addr.port}`;

    try {
      const checks = [
        ['/llms.txt', 'Acme Platform Docs'],
        ['/sitemap.xml', 'https://docs.example.com/pricing'],
        ['/robots.txt', 'Sitemap: https://docs.example.com/sitemap.xml'],
        ['/.well-known/mcp.json', 'https://api.example.test/mcp'],
        ['/index.html', '<title>Acme Docs</title>'],
      ];
      for (const [reqPath, needle] of checks) {
        const res = await httpGetText(`${baseUrl}${reqPath}`);
        assert.equal(res.status, 200, `expected 200 for ${reqPath}`);
        assert.ok(res.body.includes(needle), `expected "${needle}" in ${reqPath}`);
      }
    } finally {
      await new Promise((resolvePromise) => {
        server.close(resolvePromise);
      });
    }

    // 4. Inline <script> CSP violation triggers exit 1
    writeFileSync(
      join(siteDir, 'index.html'),
      '<!doctype html><html><body><script>window.x = 1;</script></body></html>\n'
    );
    const auditCspFail = runBin(['audit', siteDir, '--require-mcp']);
    assert.equal(auditCspFail.status, 1);
    assert.ok(auditCspFail.stderr.includes('ERROR:'));

    // 5. Restore clean HTML, trigger JS perf-budget violation -> exit 1
    writeFileSync(join(siteDir, 'index.html'), cleanHtml);
    writeFileSync(join(siteDir, 'app.js'), 'x'.repeat(200));
    const auditBudgetFail = runBin(['audit', siteDir, '--require-mcp', '--max-js-bytes', '64']);
    assert.equal(auditBudgetFail.status, 1);
    assert.ok(auditBudgetFail.stderr.includes('ERROR:'));
  } finally {
    rmSync(workDir, { recursive: true, force: true });
  }
});
