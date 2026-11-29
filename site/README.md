# Clarity docs site

The Clarity documentation site: an [Astro](https://astro.build) site with the
[Starlight](https://starlight.astro.build) theme. It deploys to GitHub Pages at
`https://nrynss.github.io/clarity` through `.github/workflows/docs.yml`, on
pushes to `main` that touch `site/`. It is not part of `tools/check.sh`.

## Run locally

Use Node.js 24, as the workflow does, and npm.

```sh
cd site
npm install
npm run dev        # http://localhost:4321/clarity/
npm run build      # writes dist/ and checks every internal link
npm run preview
```

`npm run build` runs `scripts/check-links.mjs` after Astro: every internal
link, asset and `#fragment` in `dist/` must resolve, or the build fails.

## Layout

- `src/content/docs/`: the pages. The landing page is `index.mdx`; the
  sidebar order is in `astro.config.mjs`. People-facing pages come first;
  `technical/` is for judges and developers.
- `src/components/`: `Mark.astro` (the app's verdict and source marks,
  drawn inline), `VerdictCards.astro`, `PathSteps.astro`, `Figure.astro`
  and `Mermaid.astro` (diagrams in the browser, in the site's colours).
- `src/styles/custom.css`: fonts and colours, from the app's palette.
- `public/img/`: copies of `docs/img/*.svg`. When a graphic changes there,
  copy it here too.

## Content rules

Every number on the site comes from the README, `docs/` or the task diary,
and matches it. Plain language as T8.11 defines it, British spelling as in
the rest of the repository, invented messages only, and no third-party marks
beyond Google's platform names.

## The scan in the browser (T8.13)

T8.13 adds `src/content/docs/live-scan.mdx`, `src/components/LiveScan.astro`
and `public/wasm/`. Two marked places wait for it: the commented
`T8.13-LIVE-SCAN` sidebar group in `astro.config.mjs`, and the
`T8.13-LIVE-SCAN` comment on the landing page above "Where to go next".
