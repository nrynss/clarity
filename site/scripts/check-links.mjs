// Checks every internal link and asset in the built site (dist/).
// Every href, src and srcset under the site's base (/clarity/) must name a
// file in dist/, and every #fragment must name an id on the target page.
// External links are listed by host but not fetched. Run after `npm run build`.
import { readFileSync, readdirSync, existsSync, statSync } from 'node:fs';
import { join, dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const BASE = '/clarity/';
const dist = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'dist');
if (!existsSync(dist)) {
  console.error('dist/ is missing: run `npm run build` first');
  process.exit(2);
}

function walk(dir) {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}

const pages = walk(dist).filter((p) => p.endsWith('.html'));
const idCache = new Map();
function idsOf(file) {
  if (!idCache.has(file)) {
    const html = readFileSync(file, 'utf8');
    idCache.set(file, new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])));
  }
  return idCache.get(file);
}

function targetFile(path) {
  const rel = decodeURIComponent(path.slice(BASE.length));
  const p = join(dist, rel);
  if (rel === '' || rel.endsWith('/')) return join(p, 'index.html');
  if (existsSync(p) && statSync(p).isFile()) return p;
  if (existsSync(join(p, 'index.html'))) return join(p, 'index.html');
  return p;
}

const broken = [];
const external = new Map();
let checked = 0;
for (const page of pages) {
  const html = readFileSync(page, 'utf8');
  const refs = [...html.matchAll(/\s(?:href|src)="([^"]+)"/g)].map((m) => m[1]);
  for (const m of html.matchAll(/\ssrcset="([^"]+)"/g)) {
    for (const part of m[1].split(',')) refs.push(part.trim().split(/\s+/)[0]);
  }
  for (const raw of refs) {
    const ref = raw.replace(/&amp;/g, '&');
    if (/^(mailto:|tel:|data:|javascript:)/.test(ref)) continue;
    if (/^https?:\/\//.test(ref)) {
      const host = new URL(ref).host;
      external.set(host, (external.get(host) ?? 0) + 1);
      continue;
    }
    let url;
    if (ref.startsWith('#')) {
      url = new URL(ref, 'https://site.invalid' + '/' + page.slice(dist.length + 1).replace(/index\.html$/, ''));
      url = new URL(BASE.slice(0, -1) + url.pathname + url.hash, 'https://site.invalid');
    } else if (ref.startsWith('/')) {
      url = new URL(ref, 'https://site.invalid');
    } else {
      const pagePath = BASE + page.slice(dist.length + 1).replace(/index\.html$/, '');
      url = new URL(ref, 'https://site.invalid' + pagePath);
    }
    checked++;
    if (!url.pathname.startsWith(BASE) && url.pathname !== BASE.slice(0, -1)) {
      broken.push(`${page.slice(dist.length)}: ${raw} (outside ${BASE})`);
      continue;
    }
    const file = targetFile(url.pathname.startsWith(BASE) ? url.pathname : BASE);
    if (!existsSync(file)) {
      broken.push(`${page.slice(dist.length)}: ${raw} (no file)`);
      continue;
    }
    const frag = decodeURIComponent(url.hash.slice(1));
    if (frag && file.endsWith('.html') && !idsOf(file).has(frag)) {
      broken.push(`${page.slice(dist.length)}: ${raw} (no #${frag})`);
    }
  }
}

console.log(`pages: ${pages.length}, internal links and assets checked: ${checked}`);
console.log('external hosts (not fetched):');
for (const [host, n] of [...external].sort()) console.log(`  ${host} (${n})`);
if (broken.length) {
  console.log(`broken: ${broken.length}`);
  for (const b of broken) console.log('  ' + b);
  process.exit(1);
}
console.log('broken: 0');
