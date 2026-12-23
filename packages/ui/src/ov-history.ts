// <ov-history>: the services' history side by side (docs/OVERSIGHT.md §7, §12): one metric (a preset of the scenario's
// default metrics source: containerCpu, containerMemory, httpRate…) over a range, a line per service checked in the list
// beside it, each with its own colour (the list is the legend). It asks oversight-ops, which asks each service's source
// through its adapter (Prometheus, VictoriaMetrics…). Properties: opsApi, getToken, lang, services (the ids to offer),
// initial (the ids drawn at first; default the first five offered). Events: ov-error.
import { LitElement, css, html, nothing, unsafeCSS } from 'lit'
import { createOpsClient, type OversightError, type TokenSource } from './client.ts'
import { CHART_STYLES, lineChart, seriesColor } from './chart.ts'
import { formatValue, presetUnit } from './format.ts'
import { presetTitle, t } from './texts.ts'
import type { Series } from './types.ts'

const RANGES = [900, 3600, 21600, 86400, 604800]
const rangeText = (secs: number) => secs < 3600 ? `${secs / 60} min` : secs < 86400 ? `${secs / 3600} h` : `${secs / 86400} d`
const PREFERRED = ['containerCpu', 'containerMemory', 'containerNetwork', 'containerDiskIo', 'httpRate', 'httpErrors', 'httpP95', 'cpu', 'memory', 'up']
const rank = (p: string) => { const i = PREFERRED.indexOf(p); return i < 0 ? PREFERRED.length : i }

export class OvHistory extends LitElement {
	static override properties = {
		opsApi: { type: String, attribute: 'ops-api' },
		lang: { type: String },
		services: { attribute: false },
		initial: { attribute: false },
		checked: { state: true },
		getToken: { attribute: false },
		presets: { state: true },
		preset: { state: true },
		range: { state: true },
		series: { state: true },
		errors: { state: true },
		error: { state: true },
		filter: { state: true }
	}

	opsApi = ''
	lang = 'en'
	services: string[] = []
	initial?: string[]
	checked?: string[]
	getToken?: TokenSource
	presets?: string[]
	preset?: string
	range = 3600
	series?: Series[]
	errors: Record<string, string> = {}
	error?: string
	filter = ''
	private abort?: AbortController
	private timer?: ReturnType<typeof setTimeout>

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		h3 { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 14px; margin: 18px 0 8px; }
		select, input, button { font: inherit; font-size: 12px; color: inherit; background: transparent; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 3px 8px; }
		.body { display: grid; grid-template-columns: minmax(0, 1fr) 220px; gap: 14px; }
		@media (max-width: 760px) { .body { grid-template-columns: minmax(0, 1fr); } }
		.list { border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; padding: 6px; max-height: 320px; overflow: auto; font-size: 12px; }
		.list label { display: flex; align-items: center; gap: 6px; padding: 2px 4px; border-radius: 4px; cursor: pointer; }
		.list label:hover { background: color-mix(in srgb, var(--ov-accent, #2f6fde) 6%, transparent); }
		.list .sw { width: 10px; height: 10px; border-radius: 2px; flex: none; }
		.list .v { margin-left: auto; font-variant-numeric: tabular-nums; color: var(--ov-muted, #6b7785); }
		.list .err { color: var(--ov-blocked, #d64545); }
		.tools { display: flex; gap: 4px; margin-bottom: 6px; }
		.tools input { flex: 1; min-width: 0; }
		.muted { color: var(--ov-muted, #6b7785); }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 8px; }
		${unsafeCSS(CHART_STYLES)}
		.chart { --ov-chart-height: 260px; }
	`

	override connectedCallback () {
		super.connectedCallback()
		this.start()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		clearTimeout(this.timer)
		this.abort?.abort()
	}

	override willUpdate (changed: Map<string, unknown>) {
		if ((changed.has('services') || changed.has('initial')) && this.checked === undefined && this.services.length) {
			this.checked = (this.initial?.length ? this.initial : this.services.slice(0, 5)).filter(id => this.services.includes(id))
			if (this.preset) this.load()
		}
	}

	private ops () { return createOpsClient(this.opsApi, this.getToken) }

	private async start () {
		if (!this.opsApi) return
		try {
			const sources = await this.ops().sources()
			const name = sources.defaultMetrics ?? Object.keys(sources.metrics)[0]
			this.presets = [...(name ? sources.metrics[name] ?? [] : [])].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))
			this.preset = this.presets[0]
			this.load()
		} catch (e) { this.fail(e) }
	}

	/** The checked services' series; again every minute */
	async load () {
		clearTimeout(this.timer)
		this.abort?.abort()
		const ids = this.checked ?? []
		if (!this.preset || !ids.length) { this.series = []; this.errors = {}; return }
		this.abort = new AbortController()
		try {
			const r = await this.ops().compare(ids, this.preset, this.range, this.abort.signal)
			this.series = r.series
			this.errors = r.errors
			this.error = undefined
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.fail(e)
		}
		if (this.isConnected) this.timer = setTimeout(() => this.load(), 60000)
	}

	private fail (e: unknown) {
		this.error = (e as Error).message
		this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
	}

	private toggle (id: string, on: boolean) {
		const now = new Set(this.checked ?? [])
		if (on) now.add(id); else now.delete(id)
		this.checked = this.services.filter(s => now.has(s))
		this.load()
	}

	private setAll (on: boolean) {
		const shown = this.visible()
		const now = new Set(this.checked ?? [])
		for (const id of shown) if (on) now.add(id); else now.delete(id)
		this.checked = this.services.filter(s => now.has(s))
		this.load()
	}

	private visible () {
		const f = this.filter.trim().toLowerCase()
		return f ? this.services.filter(s => s.toLowerCase().includes(f)) : this.services
	}

	override render () {
		const L = this.lang
		if (!this.opsApi) return nothing
		const preset = this.preset ?? ''
		const unit = presetUnit(preset)
		const color = (id: string) => seriesColor(this.services.indexOf(id))
		const series = this.series ?? []
		const last = new Map<string, number | undefined>()
		for (const s of series) {
			const id = s.labels.service
			last.set(id, (last.get(id) ?? 0) + (s.points.at(-1)?.[1] ?? 0))
		}
		const checked = new Set(this.checked ?? [])
		return html`
			<h3>${t(L, 'history')}
				<select @change=${(e: Event) => { this.preset = (e.target as HTMLSelectElement).value; this.series = undefined; this.load() }}>
					${(this.presets ?? []).map(p => html`<option value=${p} ?selected=${p === preset}>${presetTitle(L, p)}</option>`)}
				</select>
				<select @change=${(e: Event) => { this.range = Number((e.target as HTMLSelectElement).value); this.series = undefined; this.load() }}>
					${RANGES.map(r => html`<option value=${r} ?selected=${r === this.range}>${t(L, 'last')} ${rangeText(r)}</option>`)}
				</select></h3>
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			<div class="body">
				<div>${this.series === undefined ? html`<div class="muted">${t(L, 'loading')}</div>`
					: lineChart(series, unit, t(L, 'noData'), preset, { colors: series.map(s => color(s.labels.service)), legend: false })}</div>
				<div>
					<div class="tools"><input placeholder=${t(L, 'search')} .value=${this.filter} @input=${(e: Event) => { this.filter = (e.target as HTMLInputElement).value }}>
						<button title=${t(L, 'all')} @click=${() => this.setAll(true)}>✓</button><button title=${t(L, 'none')} @click=${() => this.setAll(false)}>✕</button></div>
					<div class="list">${this.visible().map(id => html`<label title=${this.errors[id] ?? id}>
						<input type="checkbox" .checked=${checked.has(id)} @change=${(e: Event) => this.toggle(id, (e.target as HTMLInputElement).checked)}>
						<span class="sw" style="background:${color(id)}"></span>
						<span>${id.split('/').slice(1).join('/') || id}</span>
						${this.errors[id] ? html`<span class="v err">!</span>` : checked.has(id) && last.has(id) ? html`<span class="v">${formatValue(last.get(id), unit)}</span>` : nothing}
					</label>`)}</div>
				</div>
			</div>`
	}
}

if (!customElements.get('ov-history')) customElements.define('ov-history', OvHistory)

declare global {
	interface HTMLElementTagNameMap { 'ov-history': OvHistory }
}
