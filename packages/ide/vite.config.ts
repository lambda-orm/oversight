// The IDE: the page and its assets in dist/ (the backend serves them); in development, /ov/ goes to the backend on :8080.
import { defineConfig } from 'vite'

export default defineConfig({
	base: './',
	build: { outDir: 'dist', emptyOutDir: true, sourcemap: true },
	server: { proxy: { '/ov/': 'http://127.0.0.1:8080' } }
})
