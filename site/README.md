# Clarity product site

The Clarity product site: a plain [Astro](https://astro.build) site. It
deploys to GitHub Pages at `https://nrynss.github.io/clarity` through
`.github/workflows/docs.yml`, on pushes to `main` that touch `site/`. It is
not part of `tools/check.sh`.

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
`astro preview` detaches in Astro 7; stop it with `npx astro preview stop`.

## Layout

- `src/pages/`: four pages and the 404. `index.astro` is the home page, one
  long page with the scan in the browser on it; then `install.astro` (Get
  the app), `privacy.astro` and `developers.astro` (For developers).
- `src/layouts/Base.astro`: the head, the top bar, the footer, and the light
  and dark theme with its toggle.
- `src/components/`: `ArchDiagram.astro` (the architecture diagram, drawn
  as inline SVG in the site's colours, wide for desktop and tall for a
  phone), `LiveScan.astro` (the scan in the browser, T8.13), `Mark.astro`
  (the app's verdict marks) and `Phone.astro` (an app screenshot in a phone
  outline).
- `src/styles/site.css`: fonts and colour tokens, from the app's palette.
- `public/img/app/`: screenshots of the signed release build (T8.9), with
  invented messages only, as 600 px WebP.
- `public/wasm/`: the engine for the browser, built by
  `tools/build-wasm.sh`. Do not edit it by hand.

## Content rules

Every number on the site comes from the README, `docs/` or the task diary,
and matches it. Plain language as T8.11 defines it, British spelling as in
the rest of the repository, invented messages only, and no third-party marks
beyond Google's platform names.
