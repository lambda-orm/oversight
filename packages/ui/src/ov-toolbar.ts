// <ov-toolbar>: the bar over everything, as the one of the Data Gateway's IDE: icons with their tooltip, always in the same
// place, by groups (what is edited, undo and redo, the zoom, the export) and, on the right, the refresh and the search;
// what doesn't apply to what is shown is disabled. <ov-services> has one with what its tab offers (event `ov-tools`), or
// gives it to the one of its page (its property `toolbar`). Properties: tools (by name), search, lang, only (just the
// tools there are, without the search). Slot `start`: what goes first (a brand).
import { LitElement, css, html, nothing } from 'lit'
import { icon, type IconName } from './icons.ts'
import { t, type TextKey } from './texts.ts'

export type ToolName = 'edit' | 'save' | 'cancel' | 'automatic' | 'undo' | 'redo' | 'zoomOut' | 'zoomIn' | 'fit' | 'png' | 'refresh'
export interface Tool { run: () => void, disabled?: boolean, pressed?: boolean, /** written before it: the zoom */ text?: string }
export type Tools = Partial<Record<ToolName, Tool>>
export interface ToolSearch { value: string, input: (value: string) => void }

const GROUPS: ToolName[][] = [['edit', 'save', 'cancel', 'automatic'], ['undo', 'redo'], ['zoomOut', 'zoomIn', 'fit'], ['png']]
const KEYS: Partial<Record<ToolName, string>> = { save: 'Ctrl+S', undo: 'Ctrl+Z', redo: 'Ctrl+Y' }

export class OvToolbar extends LitElement {
	static override properties = {
		lang: { type: String },
		tools: { attribute: false },
		search: { attribute: false },
		only: { type: Boolean }
	}

	lang = 'en'
	tools: Tools = {}
	search?: ToolSearch
	only = false

	static override styles = css`
		:host { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 0; min-height: 40px; padding: 4px 8px; box-sizing: border-box; font: 13px/1.4 var(--ov-font, system-ui, sans-serif);
			color: var(--ov-fg, #1f2933); background: var(--ov-panel, color-mix(in srgb, var(--ov-muted, #6b7785) 7%, var(--ov-bg, #fff))); border-bottom: 1px solid var(--ov-border, #d9dee4); }
		.group { display: inline-flex; align-items: center; gap: 2px; padding-right: 8px; margin-right: 8px; border-right: 1px solid var(--ov-border, #d9dee4); }
		.group:has(+ .end) { border-right: 0; }
		button { display: inline-flex; align-items: center; justify-content: center; width: 30px; height: 30px; padding: 0; color: inherit; background: none; border: 1px solid transparent; border-radius: 4px; cursor: pointer; }
		button:hover:not(:disabled), button:focus-visible { border-color: var(--ov-border, #d9dee4); background: var(--ov-bg, #fff); }
		button:focus-visible { outline: 2px solid var(--ov-accent, #2f6fde); outline-offset: -1px; }
		button:disabled { opacity: .35; cursor: default; }
		button[aria-pressed=true] { border-color: var(--ov-accent, #2f6fde); color: var(--ov-accent, #2f6fde); background: var(--ov-bg, #fff); }
		.text { min-width: 40px; text-align: center; font-size: 12px; color: var(--ov-muted, #6b7785); font-variant-numeric: tabular-nums; }
		.end { margin-left: auto; display: inline-flex; align-items: center; gap: 6px; flex: 0 1 300px; min-width: 200px; justify-content: flex-end; }
		.search { position: relative; display: inline-flex; align-items: center; flex: 1 1 auto; }
		.search svg { position: absolute; left: 8px; color: var(--ov-muted, #6b7785); pointer-events: none; }
		input { width: 100%; height: 30px; box-sizing: border-box; padding: 0 8px 0 30px; font: inherit; color: inherit; background: var(--ov-bg, #fff); border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; }
		input:disabled { opacity: .5; }
	`

	private tool (name: ToolName) {
		const tool = this.tools[name]
		if (!tool && this.only) return nothing
		const label = t(this.lang, name as TextKey)
		return html`<button type="button" aria-label=${label} title=${KEYS[name] ? `${label} (${KEYS[name]})` : label} ?disabled=${!tool || tool.disabled}
			aria-pressed=${tool?.pressed === undefined ? nothing : String(tool.pressed)} @click=${() => tool?.run()}>${icon(name as IconName)}</button>
			${tool?.text ? html`<span class="text">${tool.text}</span>` : nothing}`
	}

	override connectedCallback () {
		super.connectedCallback()
		this.setAttribute('role', 'toolbar')
	}

	override render () {
		const groups = this.only ? GROUPS.map(g => g.filter(name => this.tools[name])).filter(g => g.length) : GROUPS
		const refresh = this.tool('refresh')
		return html`<slot name="start"></slot>
			${groups.map(g => html`<span class="group" role="group">${g.map(name => this.tool(name))}</span>`)}
			${this.only ? html`<span class="end" style="flex:none;min-width:0">${refresh}</span>` : html`<span class="end">${refresh}
				<span class="search">${icon('search', 16)}<input type="search" aria-label=${t(this.lang, 'search')} placeholder=${t(this.lang, 'search')} spellcheck="false"
					?disabled=${!this.search} .value=${this.search?.value ?? ''} @input=${(e: Event) => this.search?.input((e.target as HTMLInputElement).value)}></span></span>`}`
	}
}

if (!customElements.get('ov-toolbar')) customElements.define('ov-toolbar', OvToolbar)

declare global {
	interface HTMLElementTagNameMap { 'ov-toolbar': OvToolbar }
}
