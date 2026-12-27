// The themes of the IDE, the same ones as the Data Gateway's: each one with its colors and whether it is dark. `system` takes light or dark as
// the system says. No DOM: node --test.
export interface ThemeColors { background: string, surface: string, border: string, text: string, muted: string, primary: string }
export interface Theme { id: string, name: string, dark: boolean, colors: ThemeColors }

export const THEMES: Theme[] = [
	{ id: 'light', name: 'Light', dark: false, colors: { background: '#f7f8fa', surface: '#ffffff', border: '#e5e7eb', text: '#111827', muted: '#6b7280', primary: '#2f6fed' } },
	{ id: 'dark', name: 'Dark', dark: true, colors: { background: '#0f172a', surface: '#1e293b', border: '#334155', text: '#f1f5f9', muted: '#94a3b8', primary: '#3b82f6' } },
	{ id: 'dracula', name: 'Dracula', dark: true, colors: { background: '#21222c', surface: '#282a36', border: '#44475a', text: '#f8f8f2', muted: '#a4acc9', primary: '#bd93f9' } },
	{ id: 'night', name: 'Night', dark: true, colors: { background: '#16161e', surface: '#1a1b26', border: '#292e42', text: '#c0caf5', muted: '#787c99', primary: '#7aa2f7' } },
	{ id: 'nord', name: 'Nord', dark: true, colors: { background: '#2e3440', surface: '#3b4252', border: '#4c566a', text: '#eceff4', muted: '#a3adbf', primary: '#88c0d0' } },
	{ id: 'solarized-light', name: 'Solarized Light', dark: false, colors: { background: '#eee8d5', surface: '#fdf6e3', border: '#e0d9c3', text: '#073642', muted: '#657b83', primary: '#268bd2' } },
	{ id: 'solarized-dark', name: 'Solarized Dark', dark: true, colors: { background: '#00212b', surface: '#002b36', border: '#0d4150', text: '#eee8d5', muted: '#839496', primary: '#268bd2' } },
	{ id: 'monokai', name: 'Monokai', dark: true, colors: { background: '#1e1f1c', surface: '#272822', border: '#3e3d32', text: '#f8f8f2', muted: '#a59f85', primary: '#66d9ef' } },
	{ id: 'high-contrast', name: 'High Contrast', dark: false, colors: { background: '#ffffff', surface: '#ffffff', border: '#000000', text: '#000000', muted: '#2b2b2b', primary: '#0033cc' } }
]

export const SYSTEM = 'system'

export const themeOf = (id: string, systemDark: boolean): Theme =>
	THEMES.find(t => t.id === id) ?? THEMES.find(t => t.id === (systemDark ? 'dark' : 'light'))!

/** How bright a color is, from 0 to 1 (WCAG) */
const luminance = (hex: string): number => {
	const [r, g, b] = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255).map(c => c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
	return 0.2126 * r + 0.7152 * g + 0.0722 * b
}
const DARK = '#0b1220'

export const contrast = (a: string, b: string): number => {
	const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p)
	return (x + 0.05) / (y + 0.05)
}

/** The variables of app.css, that the elements of oversight-ui take too */
export const variablesOf = ({ colors }: Theme): Record<string, string> => ({
	'--ov-bg': colors.surface,
	'--side': colors.background,
	'--ov-fg': colors.text,
	'--ov-muted': colors.muted,
	'--ov-border': colors.border,
	'--ov-accent': colors.primary,
	// what is written over the accent
	'--ov-on-accent': contrast('#ffffff', colors.primary) >= contrast(DARK, colors.primary) ? '#ffffff' : DARK
})
