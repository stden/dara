#!/usr/bin/env node
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import {
  auditStaticSite,
  generateLlmsTxt,
  generateRobotsTxt,
  generateSitemapXml,
  generateWellKnownMcp,
} from '../src/index.mjs';

function usage() {
  console.error(
    'Usage:\n' +
      '  dara-geo-lint audit <static-dir> [--require-mcp] [--max-total-bytes <n>] [--max-js-bytes <n>]\n' +
      '  dara-geo-lint emit <config.json> <out-dir>'
  );
}

const args = process.argv.slice(2);
const cmd = args[0];

if (cmd === 'audit' && args[1]) {
  const dir = resolve(args[1]);
  const requireMcpManifest = args.includes('--require-mcp');
  const budget = { maxByExtension: {} };

  const totalIdx = args.indexOf('--max-total-bytes');
  if (totalIdx !== -1 && args[totalIdx + 1]) {
    budget.maxTotalBytes = Number(args[totalIdx + 1]);
  }
  const jsIdx = args.indexOf('--max-js-bytes');
  if (jsIdx !== -1 && args[jsIdx + 1]) {
    budget.maxByExtension['.js'] = Number(args[jsIdx + 1]);
  }

  const report = auditStaticSite(dir, { budget, requireMcpManifest });
  if (!report.ok) {
    for (const err of report.errors) {
      console.error(`ERROR: ${err}`);
    }
    process.exit(1);
  }
  console.log(`OK: audited ${dir} (${report.totalBytes} bytes)`);
} else if (cmd === 'emit' && args[1] && args[2]) {
  const spec = JSON.parse(readFileSync(resolve(args[1]), 'utf8'));
  const outDir = resolve(args[2]);
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, 'llms.txt'), generateLlmsTxt(spec.llms));
  writeFileSync(
    join(outDir, 'sitemap.xml'),
    generateSitemapXml(spec.baseUrl, spec.routes ?? ['/'])
  );
  writeFileSync(
    join(outDir, 'robots.txt'),
    generateRobotsTxt({
      sitemapUrl: `${spec.baseUrl.replace(/\/+$/, '')}/sitemap.xml`,
      ...(spec.robots ?? {}),
    })
  );
  if (spec.mcp) {
    const wk = join(outDir, '.well-known');
    mkdirSync(wk, { recursive: true });
    writeFileSync(join(wk, 'mcp.json'), generateWellKnownMcp(spec.mcp));
  }
  console.log(`OK: emitted discovery files into ${outDir}`);
} else {
  usage();
  process.exit(1);
}
