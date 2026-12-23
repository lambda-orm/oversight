// The library: one ES module that defines the elements; lit and @joint/core stay dependencies (a portal that already has them shares them).
import { defineConfig } from 'vite'

export default defineConfig({
	build: {
		lib: { entry: 'src/index.ts', formats: ['es'], fileName: () => 'oversight-ui.js' },
		rollupOptions: { external: [/^lit/, /^@joint\//] },
		sourcemap: true,
		emptyOutDir: true
	}
})
