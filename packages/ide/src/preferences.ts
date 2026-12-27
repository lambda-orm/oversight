// The preferences, in a tab of their own as in the Data Gateway's IDE: the language, and the theme by its preview.
import { html, type TemplateResult } from 'lit'
import { icon } from './icons.ts'
import { type Lang, t } from './texts.ts'
import { SYSTEM, type Theme, themeOf, THEMES } from './themes.ts'

export interface Prefs { lang: Lang, theme: string }

const LANGUAGES: [Lang, string][] = [['en', 'English'], ['es', 'Español']]

/** A theme with its own colors, not the ones of the page: a card with a text, a muted line and a button */
const swatch = (label: string, on: boolean, themes: Theme[], pick: () => void) => html`<button type="button" role="radio" aria-checked=${on ? 'true' : 'false'} class="swatch ${on ? 'on' : ''}" @click=${pick}>
	<span class="preview">${themes.map(({ colors: c }) => html`<span class="half" style="background:${c.background}"><span class="card" style="background:${c.surface};border-color:${c.border}">
		<span class="line" style="background:${c.text};width:70%"></span><span class="line" style="background:${c.muted};width:45%"></span><span class="pill" style="background:${c.primary}"></span></span></span>`)}</span>
	<span>${label}</span></button>`

export const preferences = (prefs: Prefs, set: (key: keyof Prefs, value: string) => void): TemplateResult => {
	const tr = (key: Parameters<typeof t>[1]) => t(prefs.lang, key)
	return html`<h2>${icon('settings', 18)}${tr('preferences')}</h2><section class="prefs"><strong id="language">${tr('language')}</strong>
		<div class="pills" role="radiogroup" aria-labelledby="language">${LANGUAGES.map(([v, name]) => html`<button type="button" role="radio" lang=${v} aria-checked=${v === prefs.lang ? 'true' : 'false'} class="choice ${v === prefs.lang ? 'on' : ''}" @click=${() => set('lang', v)}>${name}</button>`)}</div>
		<strong id="theme">${tr('theme')}</strong>
		<div class="swatches" role="radiogroup" aria-labelledby="theme">${swatch(tr('system'), !THEMES.some(x => x.id === prefs.theme), [themeOf('light', false), themeOf('dark', true)], () => set('theme', SYSTEM))}
			${THEMES.map(x => swatch(x.id === 'light' || x.id === 'dark' ? tr(x.id) : x.name, x.id === prefs.theme, [x], () => set('theme', x.id)))}</div></section>`
}
