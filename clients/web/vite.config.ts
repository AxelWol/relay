import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';
import headers from './security-headers.json' with { type: 'json' };

const api = process.env.RELAY_API ?? 'http://127.0.0.1:8080';
const proxy = Object.fromEntries(['/v1', '/.well-known/relay', '/hooks'].map((p) => [p, { target: api, changeOrigin: false }]));

export default defineConfig({
  plugins: [react()],
  worker: { format: 'es' },
  build: { target: 'es2023', sourcemap: true, assetsInlineLimit: 0, modulePreload: { polyfill: false } },
  server: { port: 5173, strictPort: true, proxy },
  // The preview runs with the same headers as the container, so tests notice what they block.
  preview: { port: 4173, strictPort: true, proxy, headers },
  test: { environment: 'jsdom', include: ['src/**/*.test.{ts,tsx}'], setupFiles: ['src/test-setup.ts'] },
});
