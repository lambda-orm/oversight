// <ov-history>: the history of the services (docs/OVERSIGHT.md §7, §12), a chart per metric (the presets of the scenario's
// default metrics source: containerCpu, httpRate…), each in the form that suits it (<ov-chart>). Above, for every chart:
// the range, the services (each with its colour, the same in all the charts) and the metrics; at first, all of them. It
// asks oversight-ops, which asks each service's source through its adapter (Prometheus, VictoriaMetrics…), again every
// minute. Properties: api (the services are the supervised ones of its status) or services (the ids to offer), opsApi
// (attribute ops-api), getToken, lang, initial (the ids drawn at first, all by default), barless (without its
// refresh). Events: ov-error.
import { LitElement, css, html, nothing } from 'lit'
import { createClient, createOpsClient, type OversightError, type TokenSource } from './client.ts'
import { isDashed, serviceColor } from './history.ts'
import './ov-chart.ts'
import { seesOf } from './text.ts'
import { presetTitle, t } from './texts.ts'
import type { Series } from './types.ts'

const RANGES = [900, 3600, 21600, 86400, 604800]
const rangeText = (secs: number) => secs < 3600 ? `${secs / 60} min` : secs < 86400 ? `${secs / 3600} h` : `${secs / 86400} d`
const PREFERRED = ['containerCpu', 'containerMemory', 'containerNetwork', 'containerDiskIo', 'httpRate', 'httpErrors', 'httpP95', 'cpu', 'memory', 'up']
const rank = (p: string) => { const i = PREFERRED.indexOf(p); return i < 0 ? PREFERRED.length : i }
/** How many services oversight-ops compares in a call */
const AT_ONCE = 60
const EVERY = 60000

interface Answer { series: Series[], errors: Record<string, string>, error?: string }

export class OvHistory extends LitElement {
	static override properties = {
		api: { type: String },
		view: { type: String },
		opsApi: { type: String, attribute: 'ops-api' },
		lang: { type: String },
		services: { attribute: false },
		initial: { attribute: false },
		getToken: { attribute: false },
		barless: { type: Boolean },
		found: { state: true },
		presets: { state: true },
		offServices: { state: true },
		offPresets: { state: true },
		range: { state: true },
		answers: { state: true },
		loading: { state: true },
		error: { state: true }
	}

	api = ''
	/** Only what this view shows */
	view?: string
	opsApi = ''
	lang = 'en'
	services?: string[]
	initial?: string[]
	getToken?: TokenSource
	barless = false
	found: string[] = []
	presets?: string[]
	/** What was taken out: a service that appears later is drawn */
	offServices = new Set<string>()
	offPresets = new Set<string>()
	range = 3600
	answers: Record<string, Answer> = {}
	loading = false
	error?: string
	private abort?: AbortController
	private timer?: ReturnType<typeof setTimeout>

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		.filters { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 8px 12px; align-items: baseline; margin-bottom: 14px; }
		.filters > span { color: var(--ov-muted, #6b7785); font-size: 12px; }
		.chips { display: flex; flex-wrap: wrap; gap: 5px; align-items: center; }
		select, button { font: inherit; font-size: 12px; color: inherit; background: transparent; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 3px 8px; cursor: pointer; }
		button.link { border-color: transparent; color: var(--ov-accent, #2f6fde); padding: 3px 4px; }
		.chip { display: inline-flex; align-items: center; gap: 6px; border-radius: 99px; padding: 3px 10px; }
		.chip[aria-pressed="true"] { background: color-mix(in srgb, var(--c, var(--ov-accent, #2f6fde)) 14%, transparent); border-color: var(--c, var(--ov-accent, #2f6fde)); }
		.chip[aria-pressed="false"] { color: var(--ov-muted, #6b7785); }
		.sw { width: 10px; height: 10px; border-radius: 3px; flex: none; box-sizing: border-box; border: 2px solid var(--c); background: var(--c); }
		.sw.dashed { border-style: dashed; background: transparent; }
		.chip[aria-pressed="false"] .sw { background: transparent; opacity: .6; }
		.charts { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 440px), 1fr)); gap: 14px; align-items: start; }
		.charts.loading { opacity: .6; }
		.card { border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; padding: 10px 14px; min-width: 0; }
		h3 { font-size: 13px; font-weight: 600; margin: 0 0 10px; }
		.muted { color: var(--ov-muted, #6b7785); }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 8px; font-size: 13px; }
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

	override willUpdate (changed: Map<string, unknown>) {
		if (changed.has('initial') && this.initial?.length) this.offServices = new Set(this.ids().filter(id => !this.initial!.includes(id)))
	}

	override updated (changed: Map<string, unknown>) {
		if (['api', 'opsApi', 'services', 'view'].some(p => changed.has(p) && changed.get(p) !== undefined)) this.load()
	}

	/** Every service offered, by name: the place of each one is its colour */
	private ids () { return [...this.services ?? this.found].sort() }

	private on (all: string[], off: Set<string>) { return all.filter(v => !off.has(v)) }

	/** The checked metrics of the checked services; again every minute. Meanwhile, what was drawn stays. */
	async load () {
		clearTimeout(this.timer)
		this.abort?.abort()
		if (!this.opsApi) return
		const abort = this.abort = new AbortController()
		const { signal } = abort
		this.loading = true
		try {
			const ops = createOpsClient(this.opsApi, this.getToken)
			const [sources, status] = await Promise.all([ops.sources(signal), this.services || !this.api ? undefined : createClient(this.api, this.getToken).status(signal, this.view)])
			if (status) this.found = status.services.filter(s => seesOf(s, 'metrics')).map(s => s.id)
			const name = sources.defaultMetrics ?? Object.keys(sources.metrics)[0]
			this.presets = [...(name ? sources.metrics[name] ?? [] : [])].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))
			const ids = this.on(this.ids(), this.offServices)
			const range = this.range
			const asked = await Promise.all(this.on(this.presets, this.offPresets).map(async preset => {
				const answer: Answer = { series: [], errors: {} }
				try {
					for (let i = 0; i < ids.length; i += AT_ONCE) {
						const r = await ops.compare(ids.slice(i, i + AT_ONCE), preset, range, signal)
						answer.series.push(...r.series)
						Object.assign(answer.errors, r.errors)
					}
				} catch (e) {
					if (signal.aborted) throw e
					answer.error = (e as Error).message
				}
				return [preset, answer] as const
			}))
			this.answers = { ...this.answers, ...Object.fromEntries(asked) }
			this.error = undefined
		} catch (e) {
			if (signal.aborted) return
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		}
		if (signal.aborted) return
		this.loading = false
		if (this.isConnected) this.timer = setTimeout(() => this.load(), EVERY)
	}

	/** Takes out or puts back; only what comes back has to be asked for */
	private set (key: 'offServices' | 'offPresets', values: string[], on: boolean) {
		const off = new Set(this[key])
		for (const v of values) if (on) off.delete(v); else off.add(v)
		this[key] = off
		if (on) this.load()
	}

	private chips (key: 'offServices' | 'offPresets', all: string[], text: (v: string) => string, color?: (v: string) => string) {
		const off = this[key]
		return html`<div class="chips">
			${all.map((v, i) => html`<button class="chip" aria-pressed=${off.has(v) ? 'false' : 'true'} title=${v} style=${color ? `--c:${color(v)}` : ''}
				@click=${() => this.set(key, [v], off.has(v))}>${color ? html`<span class="sw ${isDashed(i) ? 'dashed' : ''}"></span>` : nothing}${text(v)}</button>`)}
			<button class="link" ?disabled=${!off.size} @click=${() => this.set(key, all, true)}>${t(this.lang, 'all')}</button>
			<button class="link" @click=${() => this.set(key, all, false)}>${t(this.lang, 'nothing')}</button></div>`
	}

	override render () {
		const L = this.lang
		if (!this.opsApi) return html`<div class="muted">${t(L, 'noOps')}</div>`
		const ids = this.ids()
		const place = new Map(ids.map((id, i) => [id, i]))
		const colorOf = (id: string) => serviceColor(place.get(id) ?? 0)
		const dashed = (id: string) => isDashed(place.get(id) ?? 0)
		const failed = this.error ? html`<div class="error">${this.error}</div>` : nothing
		if (!this.presets) return this.error ? failed : html`<div class="muted">${t(L, 'loading')}</div>`
		const presets = this.on(this.presets, this.offPresets)
		const drawn = presets.map(preset => ({ preset, answer: this.answers[preset], series: (this.answers[preset]?.series ?? []).filter(s => !this.offServices.has(s.labels.service)) }))
		// the ones without data, last: they leave no holes among the charts
		drawn.sort((a, b) => Number(!!a.answer && !a.series.length) - Number(!!b.answer && !b.series.length))
		// the same times in every chart
		let from = Infinity, to = -Infinity
		for (const { series } of drawn) for (const { points } of series) if (points.length) { from = Math.min(from, points[0][0]); to = Math.max(to, points.at(-1)![0]) }
		return html`
			<div class="filters">
				<span>${t(L, 'range')}</span><div class="chips"><select aria-label=${t(L, 'range')} @change=${(e: Event) => { this.range = Number((e.target as HTMLSelectElement).value); this.load() }}>
					${RANGES.map(r => html`<option value=${r} ?selected=${r === this.range}>${t(L, 'last')} ${rangeText(r)}</option>`)}</select>
					${this.barless ? nothing : html`<button @click=${() => this.load()}>${t(L, 'refresh')}</button>`}</div>
				<span>${t(L, 'services')}</span>${this.chips('offServices', ids, id => id.split('/').slice(1).join('/') || id, colorOf)}
				<span>${t(L, 'metrics')}</span>${this.chips('offPresets', this.presets, p => presetTitle(L, p))}
			</div>
			${failed}
			<div class="charts ${this.loading ? 'loading' : ''}">${drawn.map(({ preset, answer, series }) => {
				const errors = Object.entries(answer?.errors ?? {}).filter(([id]) => !this.offServices.has(id))
				return html`<section class="card"><h3>${presetTitle(L, preset)}</h3>
					${answer?.error ? html`<div class="error">${answer.error}</div>` : nothing}
					${answer ? html`<ov-chart .preset=${preset} .series=${series} .colorOf=${colorOf} .dashed=${dashed} .from=${from} .to=${to} .lang=${L}></ov-chart>`
						: html`<div class="muted">${t(L, 'loading')}</div>`}
					${errors.length ? html`<div class="muted" title=${errors.map(([id, e]) => `${id}: ${e}`).join('\n')}>${t(L, 'unanswered')}: ${errors.map(([id]) => id).join(', ')}</div>` : nothing}
				</section>`
			})}</div>`
	}
}

if (!customElements.get('ov-history')) customElements.define('ov-history', OvHistory)

declare global {
	interface HTMLElementTagNameMap { 'ov-history': OvHistory }
}
