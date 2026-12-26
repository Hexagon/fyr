#!/usr/bin/env node
// Makes what ombryt needs from the rest of the repository to build fyr.guide (docs/ombryt.toml):
//
//   - site/docs/user-manual.md,       pages from the canonical docs/user/USER_MANUAL.md
//     site/docs/developer-manual.md   and docs/developer/DEVELOPER_MANUAL.md
//   - site/_data.json                 the version from Cargo.toml
//
// The files are not committed. `npm run build:site` runs this and then ombryt.

const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

const ROOT = path.resolve(__dirname, '..', '..');
const SITE = path.join(ROOT, 'docs', 'site');
const REPO_URL = 'https://github.com/Hexagon/fyr';

function readVersion() {
  const toml = fs.readFileSync(path.join(ROOT, 'Cargo.toml'), 'utf8');
  const m = toml.match(/\[workspace\.package\][^[]*?^version\s*=\s*"([^"]+)"/m);
  if (!m) throw new Error('Could not read [workspace.package] version from Cargo.toml');
  return m[1];
}

// The day a file last changed in git (needs the full history), or today for one with uncommitted changes.
function lastChanged(file) {
  const git = (...args) => execFileSync('git', args, { cwd: ROOT, encoding: 'utf8' }).trim();
  try {
    if (!git('status', '--porcelain', '--', file)) {
      const date = git('log', '-1', '--format=%cs', '--', file);
      if (date) return date;
    }
  } catch { /* not a git checkout */ }
  return new Date().toISOString().slice(0, 10);
}

const MANUALS = [
  {
    src: 'docs/user/USER_MANUAL.md',
    out: 'user-manual.md',
    data: {
      seo_title: 'Fyr User Manual: Setup, Maps, ZIM, Local AI and Troubleshooting',
      description: 'The Fyr User Manual: access control, the offline AI assistant and model tiers, adding maps, books, ZIM archives and POIs, data layout, platform notes and troubleshooting.',
      title: 'User Manual',
      nav_order: 1,
      headline: 'Fyr User Manual',
      lead: 'Operator and end-user workflows for Fyr — generated from the canonical `docs/user/USER_MANUAL.md`.',
    },
  },
  {
    src: 'docs/developer/DEVELOPER_MANUAL.md',
    out: 'developer-manual.md',
    data: {
      seo_title: 'Fyr Developer Manual: Architecture, API, AI Runtime and Releases',
      description: 'The Fyr Developer Manual: Rust workspace layout, Candle GGUF inference, access-control architecture, API endpoints, Docker multi-arch builds and the release process.',
      title: 'Developer Manual',
      nav_order: 2,
      headline: 'Fyr Developer Manual',
      lead: 'Implementation and architecture notes for contributors — generated from the canonical `docs/developer/DEVELOPER_MANUAL.md`.',
    },
  },
];

// Links in the manuals work from their place in the repository; on the site they lead to the site's pages, or to GitHub.
function siteHref(href, src) {
  if (/^https:\/\/fyr\.guide(\/|$)/.test(href)) return href.replace(/^https:\/\/fyr\.guide/, '') || '/';
  if (/^[a-z]+:/i.test(href) || href.startsWith('#')) return href;
  const [p, hash] = href.split('#');
  const file = p.startsWith('/') ? p.slice(1) : path.posix.normalize(path.posix.join(path.posix.dirname(src), p));
  const frag = hash ? `#${hash}` : '';
  const manual = MANUALS.find((m) => m.src === file);
  if (manual) return `/docs/${manual.out.replace(/\.md$/, '')}/${frag}`;
  if (file === 'docs/site/index.md') return `/${frag}`;
  return `${REPO_URL}/blob/main/${file}${frag}`;
}

function manualPage({ src, data }) {
  let fence = false;
  const body = fs.readFileSync(path.join(ROOT, src), 'utf8')
    .replace(/^# .*\n/, '') // the layout has the <h1>
    .split('\n')
    .map((line) => {
      if (/^\s*(```|~~~)/.test(line)) fence = !fence;
      if (fence) return line;
      // Split off `code`, so that only text is searched for links. GFM ends a table cell at every "|", even in
      // code (`curl … | sh`), unless it is escaped.
      return line.split(/(`[^`]*`)/)
        .map((part, i) => {
          if (i % 2) return /^\s*\|/.test(line) ? part.replace(/(?<!\\)\|/g, '\\|') : part;
          return part.replace(/\]\(([^()\s]+)\)/g, (all, href) => `](${siteHref(href, src)})`);
        })
        .join('');
    })
    .join('\n');
  const front = {
    ...data,
    published: '2026-01-01',
    updated: lastChanged(src),
    edit_url: `${REPO_URL}/edit/dev/${src}`, // not this copy
  };
  const notice = `> [!NOTE]\n> This page is generated from [${src}](${REPO_URL}/blob/main/${src}) on GitHub, the canonical source. Installation steps live on the [installation section](/#installation).\n`;
  return `---\n${Object.entries(front).map(([k, v]) => `${k}: ${JSON.stringify(v)}`).join('\n')}\n---\n${notice}\n${body}`;
}

function write(rel, content) {
  const file = path.join(SITE, rel);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, content);
  console.log(`wrote ${path.relative(ROOT, file)}`);
}

for (const manual of MANUALS) write(`docs/${manual.out}`, manualPage(manual));

write('_data.json', `${JSON.stringify({ version: readVersion() }, null, 2)}\n`);
