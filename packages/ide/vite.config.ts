// The IDE: the page and its assets in dist/ (the backend serves them); in development, /ov/ goes to the backend on :8080.
import { readFileSync } from 'node:fs'
import { defineConfig } from 'vite'

const { version } = JSON.parse(readFileSync(new URL('package.json', import.meta.url), 'utf8'))

export default defineConfig({
	base: './',
	define: { __APP_VERSION__: JSON.stringify(version) },
	build: { outDir: 'dist', emptyOutDir: true, sourcemap: true },
	server: { proxy: { '/ov/': 'http://127.0.0.1:8080' } }
})
