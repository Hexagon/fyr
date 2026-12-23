// Tailwind config for fyr.guide (docs/site); build-assets.js runs it.
const path = require('path');

const SITE = path.resolve(__dirname, '..', 'site').replace(/\\/g, '/');

module.exports = {
  content: [`${SITE}/**/*.{html,jinja,md}`],
  theme: {
    extend: {
      colors: {
        brand: {
          50: '#fff7ed',
          100: '#ffedd5',
          500: '#f97316',
          600: '#ea580c',
          900: '#7c2d12',
        },
      },
      fontFamily: {
        sans: ['Inter', 'ui-sans-serif', 'system-ui', 'sans-serif'],
        mono: ['Fira Code', 'ui-monospace', 'SFMono-Regular', 'monospace'],
      },
    },
  },
  plugins: [require('@tailwindcss/typography')],
};
