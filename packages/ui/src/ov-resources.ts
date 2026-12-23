// <ov-resources>: what every service supervised by an oversight uses now (the platform's stats, docs/OVERSIGHT.md §6.5,
// §12), the heaviest first, by CPU or by memory, each with its share as a bar; with opsApi, their history below
// (<ov-history>: a metric over time, the services checked). Properties: api, opsApi (attribute ops-api), getToken, lang,
// pollInterval (ms; 0 = never), selected (an id shown as picked). Events: ov-select (detail: { id }), ov-error.
import { LitElement, css, html, nothing, unsafeCSS } from 'lit'
import { createClient, type OversightError, type TokenSource } from './client.ts'
import { t } from './texts.ts'
import { CHART_STYLES } from './chart.ts'
import { formatBytes, formatValue, rankStats } from './format.ts'
import type { AllStats } from './types.ts'
import './ov-history.ts'

export class OvResources extends LitElement {
	static override properties = {
		api: { type: String },
		opsApi: { type: String, attribute: 'ops-api' },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		getToken: { attribute: false },
		selected: { type: String },
		stats: { state: true },
		error: { state: true },
		by: { state: true }
	}

	api = ''
	opsApi = ''
	lang = 'en'
	pollInterval = 10000
	getToken?: TokenSource
	selected?: string
	stats?: AllStats
	error?: string
	by: 'cpuPercent' | 'memoryBytes' = 'cpuPercent'
	private timer?: ReturnType<typeof setTimeout>
	private abort?: AbortController

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		header { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 8px; }
		.muted { color: var(--ov-muted, #6b7785); }
		button { padding: 5px 10px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; background: transparent; color: inherit; font: inherit; cursor: pointer; }
		button.on { border-color: var(--ov-accent, #2f6fde); color: var(--ov-accent, #2f6fde); }
		table { width: 100%; border-collapse: collapse; }
		td, th { text-align: left; padding: 5px 8px; border-bottom: 1px solid var(--ov-border, #d9dee4); font-size: 13px; vertical-align: middle; }
		th { font-weight: 500; font-size: 12px; color: var(--ov-muted, #6b7785); }
		td.n { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
		tr.row { cursor: pointer; }
		tr.row:hover td { background: color-mix(in srgb, var(--ov-accent, #2f6fde) 6%, transparent); }
		tr.picked td { background: color-mix(in srgb, var(--ov-accent, #2f6fde) 12%, transparent); }
		.id { font-family: ui-monospace, monospace; font-size: 12px; }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 8px; }
		${unsafeCSS(CHART_STYLES)}
	`

	override connectedCallback () {
		super.connectedCallback()
		this.load()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		clearTimeout(this.timer)
		this.abort?.abort()
	}

	async load () {
		clearTimeout(this.timer)
		this.abort?.abort()
		if (!this.api) return
		this.abort = new AbortController()
		try {
			this.stats = await createClient(this.api, this.getToken).allStats(this.abort.signal)
			this.error = undefined
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		}
		if (this.pollInterval > 0) this.timer = setTimeout(() => this.load(), this.pollInterval)
	}

	private idsCache?: { key: string, ids: string[] }

	/** Every service with stats, by name (one array while they don't change: <ov-history> keeps its colours) */
	private ids () {
		const ids = Object.keys(this.stats?.services ?? {}).sort()
		const key = ids.join(',')
		if (this.idsCache?.key !== key) this.idsCache = { key, ids }
		return this.idsCache.ids
	}

	override render () {
		const lang = this.lang
		if (!this.stats) return this.error ? html`<div class="error">${this.error}</div>` : html`<div class="muted">${t(lang, 'loading')}</div>`
		const rows = rankStats(this.stats, this.by)
		const maxCpu = Math.max(1, ...rows.map(([, s]) => s.cpuPercent ?? 0))
		const maxMem = Math.max(1, ...rows.map(([, s]) => s.memoryBytes ?? 0))
		const totalCpu = rows.reduce((a, [, s]) => a + (s.cpuPercent ?? 0), 0)
		const totalMem = rows.reduce((a, [, s]) => a + (s.memoryBytes ?? 0), 0)
		const errors = Object.entries(this.stats.errors)
		return html`
			<header>
				<button class=${this.by === 'cpuPercent' ? 'on' : ''} @click=${() => { this.by = 'cpuPercent' }}>${t(lang, 'byCpu')}</button>
				<button class=${this.by === 'memoryBytes' ? 'on' : ''} @click=${() => { this.by = 'memoryBytes' }}>${t(lang, 'byMemory')}</button>
				<span class="muted">${t(lang, 'total')}: ${t(lang, 'cpu')} ${formatValue(totalCpu, 'percent')} · ${t(lang, 'memory')} ${formatBytes(totalMem)}</span>
				<span style="flex:1"></span>
				<button @click=${() => this.load()}>${t(lang, 'refresh')}</button>
			</header>
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			<table>
				<thead><tr><th>${t(lang, 'service')}</th><th>${t(lang, 'cpu')}</th><th></th><th>${t(lang, 'memory')}</th><th></th>
					<th>${t(lang, 'network')}</th><th>${t(lang, 'disk')}</th><th>${t(lang, 'pids')}</th></tr></thead>
				<tbody>${rows.map(([id, s]) => html`<tr class="row ${id === this.selected ? 'picked' : ''}"
					@click=${() => this.dispatchEvent(new CustomEvent('ov-select', { detail: { id } }))}>
					<td class="id">${id.split('/').slice(1).join('/') || id}</td>
					<td class="n">${formatValue(s.cpuPercent, 'percent')}</td>
					<td><div class="bar"><span style="width:${((s.cpuPercent ?? 0) / maxCpu * 100).toFixed(1)}%"></span></div></td>
					<td class="n">${formatBytes(s.memoryBytes)}</td>
					<td><div class="bar"><span style="width:${((s.memoryBytes ?? 0) / maxMem * 100).toFixed(1)}%"></span></div></td>
					<td class="n">${formatBytes(s.networkRxBytes)} / ${formatBytes(s.networkTxBytes)}</td>
					<td class="n">${formatBytes(s.blockReadBytes)} / ${formatBytes(s.blockWriteBytes)}</td>
					<td class="n">${s.pids ?? '—'}</td>
				</tr>`)}</tbody>
			</table>
			${errors.length ? html`<div class="muted">${errors.map(([id, e]) => html`<div><span class="id">${id}</span>: ${e}</div>`)}</div>` : nothing}
			${this.opsApi ? html`<ov-history .opsApi=${this.opsApi} .lang=${lang} .getToken=${this.getToken}
				.services=${this.ids()} .initial=${rankStats(this.stats, 'cpuPercent').slice(0, 5).map(([id]) => id)}></ov-history>` : nothing}`
	}
}

if (!customElements.get('ov-resources')) customElements.define('ov-resources', OvResources)

declare global {
	interface HTMLElementTagNameMap { 'ov-resources': OvResources }
}
