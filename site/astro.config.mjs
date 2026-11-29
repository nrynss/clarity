import { defineConfig } from 'astro/config';

// The site deploys to GitHub Pages at https://nrynss.github.io/clarity.
// `base` matches the repository name, so every internal link starts with /clarity/.
export default defineConfig({
  site: 'https://nrynss.github.io',
  base: '/clarity',
  trailingSlash: 'ignore',
});
