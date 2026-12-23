#!/usr/bin/env node
// Makes what ombryt needs from the rest of the repository to build fyr.guide (docs/ombryt.toml):
//
//   - site/docs/user-manual.md,       pages from the canonical docs/user/USER_MANUAL.md
//     site/docs/developer-manual.md   and docs/developer/DEVELOPER_MANUAL.md
//   - site/css/site.css               minified Tailwind stylesheet for the classes the site uses
//   - site/_data.json                 the version from Cargo.toml and the stylesheet's hash, for the templates
//
// The files are not committed. `npm run build:site` runs this and then ombryt.

const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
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
      title: 'Fyr User Manual: Setup, Maps, ZIM, Local AI and Troubleshooting',
      description: 'The Fyr User Manual: access control, the offline AI assistant and model tiers, adding maps, books, ZIM archives and POIs, data layout, platform notes and troubleshooting.',
      h1: 'User Manual',
      headline: 'Fyr User Manual',
      lead: 'Operator and end-user workflows for Fyr — generated from the canonical <code class="text-brand-400">docs/user/USER_MANUAL.md</code>.',
    },
  },
  {
    src: 'docs/developer/DEVELOPER_MANUAL.md',
    out: 'developer-manual.md',
    data: {
      title: 'Fyr Developer Manual: Architecture, API, AI Runtime and Releases',
      description: 'The Fyr Developer Manual: Rust workspace layout, Candle GGUF inference, access-control architecture, API endpoints, Docker multi-arch builds and the release process.',
      h1: 'Developer Manual',
      headline: 'Fyr Developer Manual',
      lead: 'Implementation and architecture notes for contributors — generated from the canonical <code class="text-brand-400">docs/developer/DEVELOPER_MANUAL.md</code>.',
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
  if (file === 'docs/site/index.jinja') return `/${frag}`;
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
  const link = 'class="text-brand-600 underline"';
  const front = {
    ...data,
    published: '2026-01-01',
    updated: lastChanged(src),
    wide: true,
    toc_depth: 3,
    notice: `<p class="not-prose text-sm text-gray-600 bg-gray-200/70 border border-gray-300 rounded-lg px-4 py-3 mb-8">This page is generated from <a ${link} href="${REPO_URL}/blob/main/${src}">${src}</a> on GitHub, the canonical source. Installation steps live on the <a ${link} href="/#installation">installation section</a>.</p>`,
  };
  return `---\n${Object.entries(front).map(([k, v]) => `${k}: ${JSON.stringify(v)}`).join('\n')}\n---\n${body}`;
}

function write(rel, content) {
  const file = path.join(SITE, rel);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, content);
  console.log(`wrote ${path.relative(ROOT, file)}`);
}

for (const manual of MANUALS) write(`docs/${manual.out}`, manualPage(manual));

const css = execFileSync(
  process.execPath,
  [require.resolve('tailwindcss/lib/cli.js'), '-c', 'tailwind.config.js', '-i', 'input.css', '--minify'],
  { cwd: __dirname, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] },
);
write('css/site.css', css);

const hash = crypto.createHash('sha256').update(css).digest('hex').slice(0, 10);
write('_data.json', `${JSON.stringify({ version: readVersion(), css_hash: hash }, null, 2)}\n`);
