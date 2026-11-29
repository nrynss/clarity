import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

// The site deploys to GitHub Pages at https://nrynss.github.io/clarity.
// `base` matches the repository name, so every internal link starts with /clarity/.
export default defineConfig({
  site: 'https://nrynss.github.io',
  base: '/clarity',
  integrations: [
    starlight({
      title: 'Clarity',
      description:
        'A scam check for your Android phone. Share a message and Clarity answers REAL, FAKE, or ASK SOMEONE.',
      favicon: '/favicon.svg',
      logo: {
        src: './src/assets/clarity-mark.svg',
        alt: 'Clarity',
      },
      head: [
        {
          tag: 'link',
          attrs: { rel: 'preconnect', href: 'https://fonts.googleapis.com' },
        },
        {
          tag: 'link',
          attrs: { rel: 'preconnect', href: 'https://fonts.gstatic.com', crossorigin: '' },
        },
        {
          tag: 'link',
          attrs: {
            rel: 'stylesheet',
            href: 'https://fonts.googleapis.com/css2?family=Atkinson+Hyperlegible+Mono:wght@400;500;600&family=Atkinson+Hyperlegible+Next:ital,wght@0,400..800;1,400..700&display=swap',
          },
        },
        {
          tag: 'meta',
          attrs: { property: 'og:type', content: 'website' },
        },
      ],
      customCss: ['./src/styles/custom.css'],
      social: [
        { icon: 'github', label: 'GitHub', href: 'https://github.com/nrynss/clarity' },
      ],
      editLink: {
        baseUrl: 'https://github.com/nrynss/clarity/edit/main/site/',
      },
      expressiveCode: {
        themes: ['github-dark-default', 'github-light-default'],
        styleOverrides: {
          borderRadius: '0.75rem',
          codeFontFamily:
            "'Atkinson Hyperlegible Mono', ui-monospace, SFMono-Regular, Menlo, Consolas, monospace",
        },
      },
      // People first: using the app, then privacy, then how it learns. The
      // technical detail for judges and developers comes last.
      sidebar: [
        {
          label: 'Start here',
          items: [
            { label: 'Welcome', slug: 'index' },
            { label: 'Get the app', slug: 'install' },
            { label: 'Try it in five minutes', slug: 'try-it' },
          ],
        },
        {
          label: 'Using Clarity',
          items: [
            { label: 'Check a message', slug: 'using/check-a-message' },
            { label: 'The three answers', slug: 'using/answers' },
            { label: 'Ask someone you trust', slug: 'using/ask-someone' },
            { label: 'Trusted senders and contacts', slug: 'using/trusted-senders' },
            { label: 'Warnings from notifications', slug: 'using/notifications' },
            { label: 'The daily reminder', slug: 'using/reminder' },
          ],
        },
        // T8.13-LIVE-SCAN: T8.13 adds this group with its page. Uncomment it
        // when site/src/content/docs/live-scan.mdx exists; until then nothing
        // links to that page, so the build passes.
        // {
        //   label: 'Try the scan in your browser',
        //   items: [{ label: 'Try the scan', slug: 'live-scan' }],
        // },
        {
          label: 'Privacy and safety',
          items: [
            { label: 'The safety rule', slug: 'privacy/safety-rule' },
            { label: 'What leaves your phone', slug: 'privacy/what-leaves' },
            { label: 'Counting visits', slug: 'privacy/visit-counting' },
          ],
        },
        {
          label: 'How Clarity learns',
          items: [
            { label: 'Reports and new scams', slug: 'learning' },
            { label: 'The live run', slug: 'learning/live-run' },
          ],
        },
        {
          label: 'For judges and developers',
          items: [
            { label: 'Where hybrid inference happens', slug: 'technical/hybrid' },
            { label: 'The engine and the verdict', slug: 'technical/engine' },
            { label: 'The brain', slug: 'technical/brain' },
            { label: 'Accuracy', slug: 'technical/accuracy' },
            { label: 'Build from source', slug: 'technical/build' },
          ],
        },
        {
          label: 'Project',
          items: [
            { label: 'What comes next', slug: 'project/next' },
            { label: 'Licence and credits', slug: 'project/licence' },
            { label: 'How it was built', slug: 'project/how-it-was-built' },
          ],
        },
      ],
    }),
  ],
});
