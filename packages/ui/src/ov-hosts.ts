// <ov-hosts>: the hosts (docker) or nodes (kubernetes) of an oversight's platforms (docs/OVERSIGHT.md §6.6, §12): their
// state, system, CPUs and memory, and how much of them the supervised services use now (the sum of their stats; on a
// platform with one host every service runs there, else each instance's host). With opsApi (oversight-ops), each host's
// observability: its OpenTelemetry system.* metrics over a range (CPU, load, memory, swap, disk I/O, filesystems…, the
// `hostPresets` of the scenario; a preset with no data for the host isn't drawn). Properties: api, opsApi (attribute ops-api), getToken, lang, pollInterval (ms; 0 =
// never; the charts every minute), host (only that one, `<platform>/<name>`). Events: ov-error.
import { LitElement, css, html, nothing, unsafeCSS } from 'lit'
import { createClient, createOpsClient, type OversightError, type TokenSource } from './client.ts'
import { hostPresetTitle, t } from './texts.ts'
import { CHART_STYLES, lineChart } from './chart.ts'
import { COLORS } from './colors.ts'
import { formatBytes, formatValue, hostPresetUnit } from './format.ts'
import type { AllStats, Hosts, Series } from './types.ts'

const RANGES = [900, 3600, 21600, 86400, 604800]
const rangeText = (secs: number) => secs < 3600 ? `${secs / 60} min` : secs < 86400 ? `${secs / 3600} h` : `${secs / 86400} d`
const CHARTS_EVERY = 60000
// the usual system.* presets in this order; any other after them
const ORDER = ['cpu', 'load', 'memoryUsed', 'memory', 'swap', 'filesystem', 'diskIo', 'network']
const rank = (p: string) => { const i = ORDER.indexOf(p); return i < 0 ? ORDER.length : i }

export class OvHosts extends LitElement {
	static override properties = {
		api: { type: String },
		opsApi: { type: String, attribute: 'ops-api' },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		getToken: { attribute: false },
		host: { type: String },
		hosts: { state: true },
		stats: { state: true },
		error: { state: true },
		presets: { state: true },
		range: { state: true },
		charts: { state: true }
	}

	api = ''
	opsApi = ''
	/** Only this one: `<platform>/<name>` */
	host?: string
	presets?: string[]
	range = 3600
	/** host → preset → its series (undefined while loading, an Error's message if it failed) */
	charts: Record<string, Record<string, Series[] | string | undefined>> = {}
	private chartsTimer?: ReturnType<typeof setTimeout>
	private chartsAbort?: AbortController
	lang = 'en'
	pollInterval = 15000
	getToken?: TokenSource
	hosts?: Hosts
	stats?: AllStats
	error?: string
	private timer?: ReturnType<typeof setTimeout>
	private abort?: AbortController

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		.muted { color: var(--ov-muted, #6b7785); }
		.cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 12px; }
		.card { border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; padding: 10px 12px; }
		.title { display: flex; align-items: center; gap: 8px; font-weight: 600; margin-bottom: 6px; }
		.chip { display: inline-flex; align-items: center; gap: 4px; padding: 1px 8px; border-radius: 999px; border: 1px solid var(--ov-border, #d9dee4); font-size: 12px; font-weight: 400; }
		.dot { width: 8px; height: 8px; border-radius: 50%; display: inline-block; }
		dl { display: grid; grid-template-columns: max-content 1fr; gap: 2px 12px; margin: 0 0 8px; font-size: 13px; }
		dt { color: var(--ov-muted, #6b7785); }
		dd { margin: 0; }
		.use { display: grid; grid-template-columns: 70px 1fr max-content; gap: 6px 10px; align-items: center; font-size: 13px; }
		.use .n { font-variant-numeric: tabular-nums; }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 8px; }
		.mono { font-family: ui-monospace, monospace; font-size: 12px; }
		.card.wide { grid-column: 1 / -1; }
		.obs h3 { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 13px; margin: 14px 0 6px; }
		.obs select { font: inherit; font-size: 12px; color: inherit; background: transparent; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 2px 6px; }
		.charts { display: grid; grid-template-columns: repeat(auto-fill, minmax(420px, 1fr)); gap: 12px 18px; }
		.metric .name { font-size: 12px; font-weight: 600; margin-bottom: 2px; }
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
		clearTimeout(this.chartsTimer)
		this.chartsAbort?.abort()
	}

	async load () {
		clearTimeout(this.timer)
		this.abort?.abort()
		if (!this.api) return
		this.abort = new AbortController()
		const client = createClient(this.api, this.getToken)
		try {
			const [hosts, stats] = await Promise.all([client.hosts(this.abort.signal), client.allStats(this.abort.signal).catch(() => undefined)])
			const first = !this.hosts
			this.hosts = hosts
			this.stats = stats
			this.error = undefined
			if (first) this.loadCharts()
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		}
		if (this.pollInterval > 0) this.timer = setTimeout(() => this.load(), this.pollInterval)
	}

	/** The hosts' charts: every preset of every host over the range, again every minute */
	async loadCharts () {
		clearTimeout(this.chartsTimer)
		this.chartsAbort?.abort()
		if (!this.opsApi || !this.hosts) return
		this.chartsAbort = new AbortController()
		const signal = this.chartsAbort.signal
		const ops = createOpsClient(this.opsApi, this.getToken)
		if (this.presets === undefined) {
			try {
				this.presets = [...(await ops.sources(signal)).hostPresets ?? []].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))
			} catch (e) {
				if ((e as Error).name === 'AbortError') return
				this.presets = []
			}
		}
		const range = this.range
		await Promise.all(this.shownHosts.flatMap(({ host }) => (this.presets ?? []).map(async preset => {
			let result: Series[] | string
			try {
				result = await ops.hostMetric(host.name, preset, range, signal)
			} catch (e) {
				if ((e as Error).name === 'AbortError') return
				result = (e as Error).message
			}
			this.charts = { ...this.charts, [host.name]: { ...this.charts[host.name], [preset]: result } }
		})))
		if (!signal.aborted) this.chartsTimer = setTimeout(() => this.loadCharts(), CHARTS_EVERY)
	}

	private get shownHosts () { return (this.hosts?.hosts ?? []).filter(h => !this.host || this.host === `${h.platform}/${h.host.name}`) }

	private chartsOf (name: string) {
		const lang = this.lang
		if (!this.opsApi || !this.presets?.length) return nothing
		const mine = this.charts[name] ?? {}
		return html`<div class="obs">
			<h3>${t(lang, 'observability')}
				<select @change=${(e: Event) => { this.range = Number((e.target as HTMLSelectElement).value); this.charts = {}; this.loadCharts() }}>
					${RANGES.map(r => html`<option value=${r} ?selected=${r === this.range}>${t(lang, 'last')} ${rangeText(r)}</option>`)}
				</select></h3>
			<div class="charts">${this.presets.map(preset => {
				const c = mine[preset]
				// what the backend has nothing of (that metric isn't collected for this host) isn't drawn
				if (Array.isArray(c) && !c.some(s => s.points.length)) return nothing
				return html`<div class="metric"><div class="name">${hostPresetTitle(lang, preset)}</div>
					${c === undefined ? html`<div class="muted chart-empty">${t(lang, 'loading')}</div>`
						: typeof c === 'string' ? html`<div class="error">${c}</div>`
						: lineChart(c, hostPresetUnit(preset), t(lang, 'noData'), hostPresetTitle(lang, preset))}
				</div>`
			})}</div>
		</div>`
	}

	/** What the services use on a host: every instance there (all of them when it's its platform's only host) */
	private usedOn (name: string, only: boolean) {
		let cpu = 0
		let memory = 0
		for (const instances of Object.values(this.stats?.services ?? {})) {
			for (const i of instances) {
				if (only || i.host === name) {
					cpu += i.cpuPercent ?? 0
					memory += i.memoryBytes ?? 0
				}
			}
		}
		return { cpu, memory }
	}

	override render () {
		const lang = this.lang
		if (!this.hosts) return this.error ? html`<div class="error">${this.error}</div>` : html`<div class="muted">${t(lang, 'loading')}</div>`
		const list = this.hosts.hosts
		const errors = Object.entries(this.hosts.platformErrors)
		const perPlatform = new Map<string, number>()
		for (const h of list) perPlatform.set(h.platform, (perPlatform.get(h.platform) ?? 0) + 1)
		const bar = (share: number) => html`<div class="bar"><span style="width:${Math.min(100, share).toFixed(1)}%"></span></div>`
		return html`
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			${errors.map(([p, e]) => html`<div class="error">${t(lang, 'platform')} ${p}: ${e}</div>`)}
			${!this.shownHosts.length ? html`<div class="muted">${t(lang, 'noHosts')}</div>` : nothing}
			<div class="cards">${this.shownHosts.map(({ platform, host: h }) => {
				const ready = h.state === 'ready'
				const color = ready ? COLORS.running : h.state === 'notReady' ? COLORS.blocked : COLORS.unknown
				const used = this.stats ? this.usedOn(h.name, perPlatform.get(platform) === 1) : undefined
				const cpuShare = used && h.cpus ? used.cpu / (h.cpus * 100) * 100 : undefined
				const memShare = used && h.memoryBytes ? used.memory / h.memoryBytes * 100 : undefined
				return html`<div class="card ${this.opsApi && this.presets?.length ? 'wide' : ''}">
					<div class="title"><span class="mono">${h.name}</span>
						<span class="chip"><span class="dot" style="background:${color}"></span>${h.state}</span>
						${h.cordoned ? html`<span class="chip">cordoned</span>` : nothing}
						<span class="chip">${platform}</span></div>
					<dl>
						${h.os ? html`<dt>${t(lang, 'os')}</dt><dd>${h.os}</dd>` : nothing}
						${h.kernel ? html`<dt>${t(lang, 'kernel')}</dt><dd class="mono">${h.kernel}</dd>` : nothing}
						${h.architecture ? html`<dt>${t(lang, 'architecture')}</dt><dd>${h.architecture}</dd>` : nothing}
						${h.runtime ? html`<dt>${t(lang, 'runtime')}</dt><dd>${h.runtime}</dd>` : nothing}
						${h.cpus ? html`<dt>${t(lang, 'cpus')}</dt><dd>${h.cpus}</dd>` : nothing}
						${h.memoryBytes ? html`<dt>${t(lang, 'memory')}</dt><dd>${formatBytes(h.memoryBytes)}</dd>` : nothing}
						${h.conditions?.length ? html`<dt>${t(lang, 'health')}</dt><dd>${h.conditions.join(', ')}</dd>` : nothing}
					</dl>
					${used ? html`<div class="muted" style="font-size:12px;margin-bottom:4px">${t(lang, 'used')}</div>
						<div class="use">
							<span>${t(lang, 'cpu')}</span>${cpuShare !== undefined ? bar(cpuShare) : html`<span></span>`}<span class="n">${formatValue(used.cpu, 'percent')}${cpuShare !== undefined ? html` · ${cpuShare.toFixed(1)} %` : nothing}</span>
							<span>${t(lang, 'memory')}</span>${memShare !== undefined ? bar(memShare) : html`<span></span>`}<span class="n">${formatBytes(used.memory)}${memShare !== undefined ? html` · ${memShare.toFixed(1)} %` : nothing}</span>
						</div>` : nothing}
					${this.chartsOf(h.name)}
				</div>`
			})}</div>`
	}
}

if (!customElements.get('ov-hosts')) customElements.define('ov-hosts', OvHosts)

declare global {
	interface HTMLElementTagNameMap { 'ov-hosts': OvHosts }
}
