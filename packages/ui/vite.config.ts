// The library: one ES module that defines the elements; lit stays a dependency (a portal that already has it shares it).
import { defineConfig } from 'vite'

export default defineConfig({
	build: {
		lib: { entry: 'src/index.ts', formats: ['es'], fileName: () => 'oversight-ui.js' },
		rollupOptions: { external: [/^lit/] },
		sourcemap: true,
		emptyOutDir: true
	}
})
