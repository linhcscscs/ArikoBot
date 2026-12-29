import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { fileURLToPath } from 'node:url';

// The build goes into the Python package; copy.mjs mirrors it to the ASP.NET wwwroot. Flat output: package-data is "web/*".
export default defineConfig({
  plugins: [react({ jsxImportSource: '@i18n' })], // every text goes through src/i18n on its way to the screen
  resolve: { alias: { '@i18n': fileURLToPath(new URL('./src/i18n', import.meta.url)) } },
  base: './',
  build: { outDir: '../arikobot/web', emptyOutDir: true, assetsDir: '' },
  server: { proxy: { '/api': { target: 'http://127.0.0.1:5000', changeOrigin: false } } },
});
