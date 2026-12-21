import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import {
  CliCommand,
  DiscoveryFile,
  auditStaticSite,
  generateLlmsTxt,
  generateRobotsTxt,
  generateSitemapXml,
  generateWellKnownMcp,
} from './index.mjs';

function usage(io) {
  io.error(
    'Usage:\n' +
      '  dara-geo-lint audit <static-dir> [--require-mcp] [--max-total-bytes <n>] [--max-js-bytes <n>]\n' +
      '  dara-geo-lint emit <config.json> <out-dir>'
  );
}

/**
 * Execute the dara-geo-lint CLI entrypoint and return POSIX exit status (0 or 1).
 */
export function runCli(argv, io = { log: console.log, error: console.error }) {
  const cmd = argv[0];

  if (cmd === CliCommand.AUDIT && argv[1]) {
    const dir = resolve(argv[1]);
    const requireMcpManifest = argv.includes('--require-mcp');
    const budget = { maxByExtension: {} };

    const totalIdx = argv.indexOf('--max-total-bytes');
    if (totalIdx !== -1 && argv[totalIdx + 1]) {
      budget.maxTotalBytes = Number(argv[totalIdx + 1]);
    }
    const jsIdx = argv.indexOf('--max-js-bytes');
    if (jsIdx !== -1 && argv[jsIdx + 1]) {
      budget.maxByExtension['.js'] = Number(argv[jsIdx + 1]);
    }

    const report = auditStaticSite(dir, { budget, requireMcpManifest });
    if (!report.ok) {
      for (const err of report.errors) {
        io.error(`ERROR: ${err}`);
      }
      return 1;
    }
    io.log(`OK: audited ${dir} (${report.totalBytes} bytes)`);
    return 0;
  }

  if (cmd === CliCommand.EMIT && argv[1] && argv[2]) {
    const spec = JSON.parse(readFileSync(resolve(argv[1]), 'utf8'));
    const outDir = resolve(argv[2]);
    mkdirSync(outDir, { recursive: true });
    writeFileSync(join(outDir, DiscoveryFile.LLMS_TXT), generateLlmsTxt(spec.llms));
    writeFileSync(
      join(outDir, DiscoveryFile.SITEMAP_XML),
      generateSitemapXml(spec.baseUrl, spec.routes ?? ['/'])
    );
    writeFileSync(
      join(outDir, DiscoveryFile.ROBOTS_TXT),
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
    io.log(`OK: emitted discovery files into ${outDir}`);
    return 0;
  }

  usage(io);
  return 1;
}
