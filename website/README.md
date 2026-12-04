# Persistora website and documentation portal

Static site built with [Astro](https://astro.build) and
[Starlight](https://starlight.astro.build). Output is plain HTML/CSS with a little
client-side JavaScript from Starlight (theme toggle, mobile menu, local search index).
No external fonts, CDNs, trackers or analytics; Astro's CLI telemetry is switched off by
`scripts/astro.mjs`.

| Path | What |
|---|---|
| `src/content/docs/*.mdx` | Pages (one route each; the homepage is `index.mdx`) |
| `src/pages/api.astro`, `src/lib/openapi.ts` | API reference, generated at build time from `../docs/api/openapi.json` |
| `src/components/` | Release banner, status badges, screenshot figure |
| `src/styles/brand.css` | Brand colors (Studio's indigo + zinc), light and dark |
| `public/images/studio/` | Copies of `../docs/images/studio/` (CI fails if they differ) |
| `scripts/check-site.mjs` | Post-build checks: required pages, internal links and anchors, no third-party resources, no placeholder text, titles, descriptions, canonical URLs, alt text |

Content rules: every number must come verbatim from `docs/BENCHMARKS.md` or
`docs/DEVELOPMENT_STATUS.md` with its caveat; planned features carry the Planned badge;
install commands for unpublished artifacts (GHCR images, Helm OCI chart, PyPI, npm) say
"available after the first release is published". No testimonials, logos or usage
figures.

## Local preview

Requires Node.js ≥ 22.23.4 (CI uses Node 24).

```bash
cd website
npm ci
npm run dev                         # http://localhost:4321/persistora-db/ with live reload
npm run build && npm run preview    # production build (with checks), served from dist/
```

Every route ends in `/` (`trailingSlash: "always"`), e.g. `http://localhost:4321/persistora-db/quickstart/`.

The site URL and base path default to the GitHub Pages project site
`https://persistora-labs.github.io/persistora-db/`. For another host, set both at build time:

```bash
PERSISTORA_SITE=https://docs.example.org PERSISTORA_BASE=/ npm run build
```

## Deployment (maintainer only)

The workflow [`.github/workflows/website.yml`](../.github/workflows/website.yml) builds and
checks the site on pull requests and pushes that touch it. It deploys **only** when a
maintainer runs it manually on `main`; nothing is deployed automatically.

One-time setup:

1. **Settings → Pages → Build and deployment → Source: "GitHub Actions".**
2. **Settings → Environments → `github-pages`** (GitHub creates it when Pages is enabled):
   keep the deployment branch rule limited to `main`, and add required reviewers if every
   deployment should need an approval.
3. Optional: for a custom domain, set repository variables `WEBSITE_SITE`
   (e.g. `https://docs.example.org`) and `WEBSITE_BASE` (`/`), and configure the domain
   under Settings → Pages.

Each deployment: **Actions → Website → Run workflow → branch `main`**, then approve the
`github-pages` environment if reviewers are required. The `deploy to GitHub Pages` job
prints the published URL.
