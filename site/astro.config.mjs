import { defineConfig } from 'astro/config';

// The site deploys to GitHub Pages at its own domain, https://clarity.nryn.dev,
// so it is served from the root and every internal link starts with /.
export default defineConfig({
  site: 'https://clarity.nryn.dev',
  base: '/',
  trailingSlash: 'ignore',
});
