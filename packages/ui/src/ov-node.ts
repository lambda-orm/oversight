// <ov-node>: one service of an oversight (docs/OVERSIGHT.md §12). A header with its state and the controls this caller
// may use (start / stop / restart, each confirmed; what it can't do says why), a strip of what it uses now (the platform's
// stats, with the last samples), and four views: Overview (its properties, instances, dependencies and ports), Metrics
// (a preset over a range), Logs (the platform's, or a telemetry backend's) and Traces (<ov-traces>) — the last three
// through an `oversight ops` when opsApi points at one (the scenario's default sources are picked).
// Properties: api, opsApi (attribute ops-api), getToken, lang, serviceId (attribute service-id), pollInterval (ms, the
// service and its stats; 0 = never).
// Events: ov-action (detail: { id, action }) after a control succeeds, ov-error (detail: { message, status }),
// ov-close (the close button, shown with the `closable` attribute).
import { LitElement, css, html, nothing, unsafeCSS } from 'lit'
import { createClient, createOpsClient, type Action, type OversightError, type TokenSource } from './client.ts'
import { missingDependencies, textOf } from './text.ts'
import { presetTitle, t } from './texts.ts'
import './ov-traces.ts'
import { COLORS } from './colors.ts'
import { CHART_STYLES, lineChart, seriesColor, sparkline } from './chart.ts'
import { formatBytes, formatValue, presetUnit, totalOf } from './format.ts'
import type { InstanceStats, LogLine, Series, ServiceStatus, State, TelemetryLog, TelemetrySources } from './types.ts'

const ACTIONS: Action[] = ['start', 'restart', 'stop']
type View = 'overview' | 'metrics' | 'logs' | 'traces'
const TAILS = [100, 200, 500, 1000]
/** Seconds: 15 min, 1 h, 6 h, 24 h */
const RANGES = [900, 3600, 21600, 86400]
const PLATFORM = ''
/** How many samples of the stats are kept for the sparklines */
const SAMPLES = 60

const rangeText = (secs: number) => secs < 3600 ? `${secs / 60} min` : `${secs / 3600} h`
const localTime = (iso: string) => {
	const d = new Date(iso)
	if (Number.isNaN(d.getTime())) return iso
	const p = (n: number) => String(n).padStart(2, '0')
	return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`
}
const severityClass = (s?: string | null) => {
	const v = (s ?? '').toLowerCase()
	return /err|fatal|crit|alert|emerg|panic/.test(v) ? 'err' : /warn/.test(v) ? 'warn' : ''
}

export class OvNode extends LitElement {
	static override properties = {
		api: { type: String },
		lang: { type: String },
		serviceId: { type: String, attribute: 'service-id' },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		closable: { type: Boolean },
		getToken: { attribute: false },
		service: { state: true },
		error: { state: true },
		pending: { state: true },
		busy: { state: true },
		notice: { state: true },
		logs: { state: true },
		logsError: { state: true },
		tail: { state: true },
		follow: { state: true },
		opsApi: { type: String, attribute: 'ops-api' },
		sources: { state: true },
		logSource: { state: true },
		since: { state: true },
		filterText: { state: true },
		tlogs: { state: true },
		stats: { state: true },
		statsError: { state: true },
		presets: { state: true },
		preset: { state: true },
		range: { state: true },
		series: { state: true },
		metricError: { state: true },
		view: { state: true }
	}

	api = ''
	lang = 'en'
	serviceId = ''
	pollInterval = 5000
	closable = false
	getToken?: TokenSource
	service?: ServiceStatus
	error?: string
	/** The action waiting for its confirmation */
	pending?: Action
	busy = false
	notice?: string
	logs?: LogLine[]
	logsError?: string
	tail = 200
	follow = false
	opsApi = ''
	sources?: TelemetrySources
	/** The logs' source: PLATFORM or a telemetry source's name */
	logSource?: string
	since = 3600
	filterText = ''
	tlogs?: TelemetryLog[]
	stats?: InstanceStats[]
	statsError?: string
	presets?: string[]
	preset?: string
	range = 3600
	series?: Series[]
	metricError?: string
	view: View = 'overview'
	private history: { cpu: number[], memory: number[] } = { cpu: [], memory: [] }
	private timer?: ReturnType<typeof setTimeout>
	private logTimer?: ReturnType<typeof setTimeout>
	private abort?: AbortController

	static override styles = css`
		:host { display: block; font: 14px/1.45 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		.hero { display: flex; align-items: flex-start; gap: 14px; flex-wrap: wrap; padding-bottom: 12px; border-bottom: 1px solid var(--ov-border, #d9dee4); }
		.hero .title { min-width: 0; flex: 1; }
		.hero h2 { margin: 0; font-size: 19px; font-weight: 650; letter-spacing: -.01em; display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
		.hero .sub { margin-top: 3px; color: var(--ov-muted, #6b7785); font-size: 13px; }
		.hero .meta { margin-top: 8px; display: flex; flex-wrap: wrap; gap: 6px; }
		.pill { display: inline-flex; align-items: center; gap: 6px; padding: 2px 10px; border-radius: 999px; font-size: 12px; font-weight: 600; }
		.tag { display: inline-flex; align-items: center; gap: 4px; padding: 1px 8px; border-radius: 6px; font-size: 11.5px; color: var(--ov-muted, #6b7785); background: color-mix(in srgb, var(--ov-fg, #1f2933) 5%, transparent); }
		.tag b { color: var(--ov-fg, #1f2933); font-weight: 600; }
		.dot { width: 8px; height: 8px; border-radius: 50%; display: inline-block; flex: none; }
		.actions { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
		.confirm { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; padding: 6px 8px; border-radius: 8px; background: color-mix(in srgb, var(--ov-degraded, #d99a1e) 12%, transparent); }
		button, select { padding: 5px 11px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 7px; background: var(--ov-bg, transparent); color: inherit; font: inherit; font-size: 13px; cursor: pointer; }
		button:hover:not([disabled]) { border-color: var(--ov-accent, #2f6fde); }
		button[disabled] { opacity: .45; cursor: not-allowed; }
		button.danger { border-color: color-mix(in srgb, var(--ov-blocked, #d64545) 60%, transparent); color: var(--ov-blocked, #d64545); }
		button.primary { background: var(--ov-accent, #2f6fde); border-color: var(--ov-accent, #2f6fde); color: #fff; }
		button.icon { padding: 4px 9px; }
		.kpis { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 10px; margin: 14px 0 4px; }
		.kpi { border: 1px solid var(--ov-border, #d9dee4); border-radius: 10px; padding: 9px 12px 8px; background: color-mix(in srgb, var(--ov-fg, #1f2933) 1.5%, transparent); min-width: 0; }
		.kpi .k { font-size: 11px; color: var(--ov-muted, #6b7785); text-transform: uppercase; letter-spacing: .05em; font-weight: 500; }
		.kpi .v { font-size: 20px; font-weight: 650; font-variant-numeric: tabular-nums; letter-spacing: -.01em; margin-top: 2px; }
		.kpi .s { font-size: 12px; color: var(--ov-muted, #6b7785); font-variant-numeric: tabular-nums; }
		.kpi .s b { color: var(--ov-fg, #1f2933); font-weight: 500; }
		nav { display: flex; gap: 2px; border-bottom: 1px solid var(--ov-border, #d9dee4); margin: 14px 0 12px; }
		nav button { border: none; border-radius: 0; border-bottom: 2px solid transparent; margin-bottom: -1px; padding: 7px 12px; color: var(--ov-muted, #6b7785); background: transparent; }
		nav button.on { color: var(--ov-fg, #1f2933); border-bottom-color: var(--ov-accent, #2f6fde); font-weight: 600; }
		nav button:hover { color: var(--ov-fg, #1f2933); }
		.toolbar { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 10px; }
		.toolbar .spacer { flex: 1; }
		.toolbar input[type=search] { padding: 5px 9px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 7px; background: transparent; color: inherit; font: inherit; font-size: 13px; min-width: 140px; }
		.grid2 { display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 12px; }
		.card { border: 1px solid var(--ov-border, #d9dee4); border-radius: 10px; padding: 10px 12px; min-width: 0; }
		.card h4 { margin: 0 0 8px; font-size: 11.5px; text-transform: uppercase; letter-spacing: .05em; color: var(--ov-muted, #6b7785); font-weight: 600; }
		.card.full { grid-column: 1 / -1; }
		table { width: 100%; border-collapse: collapse; }
		td, th { text-align: left; padding: 5px 6px; border-bottom: 1px solid color-mix(in srgb, var(--ov-border, #d9dee4) 60%, transparent); vertical-align: middle; font-size: 13px; }
		tr:last-child td { border-bottom: none; }
		th { font-weight: 500; font-size: 11px; text-transform: uppercase; letter-spacing: .04em; color: var(--ov-muted, #6b7785); }
		.mono { font-family: ui-monospace, monospace; font-size: 12px; }
		.muted { color: var(--ov-muted, #6b7785); }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 8px; color: var(--ov-blocked, #d64545); margin: 10px 0; background: color-mix(in srgb, var(--ov-blocked, #d64545) 6%, transparent); }
		.notice { padding: 7px 10px; border-radius: 8px; background: color-mix(in srgb, var(--ov-running, #2e9b5e) 12%, transparent); margin: 10px 0; }
		dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 5px 16px; margin: 0; font-size: 13px; }
		dt { color: var(--ov-muted, #6b7785); }
		dd { margin: 0; min-width: 0; overflow-wrap: anywhere; }
		.dep { display: flex; align-items: center; gap: 8px; padding: 4px 0; font-size: 13px; }
		.dep .mono { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
		.nowrap { white-space: nowrap; }
		td.nets { font-size: 12px; line-height: 1.5; }
		td.nets .mono { font-size: 11.5px; }
		.ports { display: flex; flex-wrap: wrap; gap: 6px; }
		pre { margin: 0; max-height: 520px; overflow: auto; padding: 10px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; font: 12px/1.5 ui-monospace, monospace; white-space: pre-wrap; word-break: break-all; background: color-mix(in srgb, var(--ov-fg, #1f2933) 3%, transparent); }
		.err { color: var(--ov-blocked, #d64545); }
		.warn { color: var(--ov-degraded, #d99a1e); }
		.time { color: var(--ov-muted, #6b7785); }
		label { display: inline-flex; align-items: center; gap: 5px; font-size: 13px; }
		${unsafeCSS(CHART_STYLES)}
		.chart { --ov-chart-height: 240px; }
	`

	override connectedCallback () {
		super.connectedCallback()
		this.load()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		clearTimeout(this.timer)
		clearTimeout(this.logTimer)
		this.abort?.abort()
	}

	override updated (changed: Map<string, unknown>) {
		if ((changed.has('serviceId') && changed.get('serviceId') !== undefined) || (changed.has('api') && changed.get('api') !== undefined)) {
			this.service = undefined
			this.logs = undefined
			this.tlogs = undefined
			this.stats = undefined
			this.presets = undefined
			this.series = undefined
			this.history = { cpu: [], memory: [] }
			this.pending = undefined
			this.notice = undefined
			this.load()
		}
	}

	private client () { return createClient(this.api, this.getToken) }
	private ops () { return createOpsClient(this.opsApi, this.getToken) }

	/** Reads the service and its logs now, then the service every pollInterval */
	async load () {
		clearTimeout(this.timer)
		this.abort?.abort()
		if (!this.api || !this.serviceId) return
		this.abort = new AbortController()
		try {
			this.service = await this.client().service(this.serviceId, this.abort.signal)
			this.error = undefined
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		}
		if (this.opsApi && this.sources === undefined) {
			try {
				this.sources = await this.ops().sources(this.abort.signal)
			} catch (e) {
				if ((e as Error).name === 'AbortError') return
				this.sources = { logs: [], metrics: {} }
			}
		}
		if (this.logSource === undefined) this.logSource = this.sources?.defaultLogs ?? PLATFORM
		if (this.service?.supervised) this.loadStats()
		if (this.opsApi && this.presets === undefined && this.service) this.loadPresets()
		if (this.logs === undefined && this.tlogs === undefined && this.service?.capabilities !== undefined) this.loadLogs()
		if (this.pollInterval > 0) this.timer = setTimeout(() => this.load(), this.pollInterval)
	}

	private async loadStats () {
		const id = this.serviceId
		try {
			const stats = await this.client().stats(id, this.abort?.signal)
			if (id !== this.serviceId) return
			this.stats = stats
			this.statsError = undefined
			const total = totalOf(stats)
			const keep = (list: number[], v?: number | null) => v == null ? list : [...list, v].slice(-SAMPLES)
			this.history = { cpu: keep(this.history.cpu, total.cpuPercent), memory: keep(this.history.memory, total.memoryBytes) }
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.stats = []
			this.statsError = (e as Error).message
		}
	}

	private async loadPresets () {
		const id = this.serviceId
		try {
			const presets = await this.ops().presets(id)
			if (id !== this.serviceId) return
			this.presets = presets
			if (!this.preset || !presets.includes(this.preset)) this.preset = presets.find(p => /rate/i.test(p)) ?? presets[0]
			this.loadMetric()
		} catch {
			this.presets = []
		}
	}

	async loadMetric () {
		const id = this.serviceId
		const preset = this.preset
		if (!preset) return
		try {
			const series = await this.ops().metric(id, preset, this.range)
			if (id !== this.serviceId || preset !== this.preset) return
			this.series = series
			this.metricError = undefined
		} catch (e) {
			this.series = []
			this.metricError = (e as Error).message
		}
	}

	async loadLogs () {
		clearTimeout(this.logTimer)
		if (!this.serviceId) return
		const id = this.serviceId
		try {
			if (this.logSource) {
				const lines = await this.ops().logs(id, { since: this.since, limit: this.tail, contains: this.filterText })
				if (id !== this.serviceId) return
				this.tlogs = lines
				this.logs = undefined
			} else {
				const lines = await this.client().logs(id, this.tail)
				if (id !== this.serviceId) return
				this.logs = lines
				this.tlogs = undefined
			}
			this.logsError = undefined
			await this.updateComplete
			const pre = this.renderRoot.querySelector('pre')
			if (pre) pre.scrollTop = pre.scrollHeight
		} catch (e) {
			if (this.logSource) this.tlogs = []
			else this.logs = []
			this.logsError = (e as Error).message
		}
		if (this.follow) this.logTimer = setTimeout(() => this.loadLogs(), 3000)
	}

	private async run (action: Action) {
		this.pending = undefined
		this.busy = true
		this.notice = undefined
		try {
			await this.client().act(this.serviceId, action)
			this.notice = `${t(this.lang, action)}: ${t(this.lang, 'done')}`
			this.dispatchEvent(new CustomEvent('ov-action', { detail: { id: this.serviceId, action } }))
		} catch (e) {
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		} finally {
			this.busy = false
		}
		await this.load()
		this.loadLogs()
	}

	private dot (state: string) {
		const c = COLORS[state as State] ?? COLORS.unknown
		return html`<span class="dot" style="background: var(--ov-${state}, ${c})"></span>`
	}

	private controls (s: ServiceStatus) {
		const lang = this.lang
		if (this.pending) {
			const a = this.pending
			return html`<div class="confirm">
				<span>${t(lang, a)} <b class="mono">${s.name}</b>?</span>
				<button class=${a === 'stop' ? 'danger' : 'primary'} @click=${() => this.run(a)}>${t(lang, 'confirm')}</button>
				<button @click=${() => { this.pending = undefined }}>${t(lang, 'cancel')}</button>
			</div>`
		}
		return html`${ACTIONS.map(a => {
			const can = s.capabilities.includes(a)
			const why = s.unavailable[a]
			return html`<button class=${a === 'stop' ? 'danger' : ''} ?disabled=${!can || this.busy} title=${can ? t(lang, a) : why ?? ''}
				@click=${() => { this.pending = a }}>${t(lang, a)}</button>`
		})}`
	}

	private logView () {
		const lang = this.lang
		const telemetry = !!this.logSource
		const many = new Set((this.logs ?? []).map(l => l.instance)).size > 1
		const lines = telemetry ? this.tlogs : this.logs
		const sources = this.sources?.logs ?? []
		return html`
			<div class="toolbar">
				${sources.length ? html`<select title=${t(lang, 'source')} @change=${(e: Event) => { this.logSource = (e.target as HTMLSelectElement).value; this.loadLogs() }}>
					<option value=${PLATFORM} ?selected=${!this.logSource}>${t(lang, 'platformLogs')}</option>
					${sources.map(n => html`<option value=${n} ?selected=${n === this.logSource}>${n}</option>`)}
				</select>` : nothing}
				${telemetry ? html`<select title=${t(lang, 'since')} @change=${(e: Event) => { this.since = Number((e.target as HTMLSelectElement).value); this.loadLogs() }}>
					${RANGES.map(r => html`<option value=${r} ?selected=${r === this.since}>${t(lang, 'last')} ${rangeText(r)}</option>`)}
				</select>` : nothing}
				<select .value=${String(this.tail)} @change=${(e: Event) => { this.tail = Number((e.target as HTMLSelectElement).value); this.loadLogs() }}>
					${TAILS.map(n => html`<option value=${n} ?selected=${n === this.tail}>${n} ${t(lang, 'lines')}</option>`)}
				</select>
				${telemetry ? html`<input type="search" placeholder=${t(lang, 'contains')} .value=${this.filterText}
					@change=${(e: Event) => { this.filterText = (e.target as HTMLInputElement).value; this.loadLogs() }}>` : nothing}
				<label><input type="checkbox" .checked=${this.follow} @change=${(e: Event) => { this.follow = (e.target as HTMLInputElement).checked; if (this.follow) this.loadLogs() }}>${t(lang, 'follow')}</label>
				<span class="spacer"></span>
				<button @click=${() => this.loadLogs()}>${t(lang, 'refresh')}</button>
			</div>
			${this.logsError ? html`<div class="error">${this.logsError}</div>` : nothing}
			${lines === undefined ? html`<div class="muted">${t(lang, 'loading')}</div>`
				: !lines.length ? html`<div class="muted">${t(lang, 'noLogs')}</div>`
				: telemetry ? html`<pre>${(this.tlogs ?? []).map(l => html`<span class=${severityClass(l.severity)}><span class="time">${localTime(l.time)} </span>${l.severity ? html`<span class="time">${l.severity.toUpperCase().padEnd(5)} </span>` : nothing}${l.text}${l.traceId ? html` <span class="time">trace=${l.traceId}</span>` : nothing}
</span>`)}</pre>`
				: html`<pre>${(this.logs ?? []).map(l => html`<span class=${l.stream === 'stderr' ? 'err' : ''}>${l.time ? html`<span class="time">${localTime(l.time)} </span>` : nothing}${many ? html`<span class="time">${l.instance} </span>` : nothing}${l.text}
</span>`)}</pre>`}`
	}

	/** The strip of what it uses now: replicas, CPU and memory with their last samples, network, disk, processes */
	private kpis (sv: ServiceStatus) {
		const lang = this.lang
		const replicas = html`<div class="kpi"><div class="k">${t(lang, 'replicas')}</div>
			<div class="v">${sv.workload.replicas.ready}<span class="muted" style="font-size:14px"> / ${sv.workload.replicas.current}</span></div>
			<div class="s">${sv.workload.health ? html`${t(lang, 'health')} <b>${sv.workload.health}</b>` : t(lang, 'ready')}</div></div>`
		if (!sv.supervised || this.stats === undefined) return html`<div class="kpis">${replicas}</div>`
		if (this.statsError) return html`<div class="kpis">${replicas}</div><div class="error">${this.statsError}</div>`
		if (!this.stats.length) return html`<div class="kpis">${replicas}<div class="kpi"><div class="k">${t(lang, 'resources')}</div><div class="s">${t(lang, 'notRunning')}</div></div></div>`
		const s = totalOf(this.stats)
		const share = s.memoryBytes != null && s.memoryLimitBytes ? s.memoryBytes / s.memoryLimitBytes * 100 : undefined
		return html`<div class="kpis">
			${replicas}
			<div class="kpi"><div class="k">${t(lang, 'cpu')}</div><div class="v">${formatValue(s.cpuPercent, 'percent')}</div>${sparkline(this.history.cpu, seriesColor(0))}</div>
			<div class="kpi"><div class="k">${t(lang, 'memory')}</div><div class="v">${formatBytes(s.memoryBytes)}</div>
				${share !== undefined ? html`<div class="s">${share.toFixed(1)} % ${t(lang, 'of')} ${formatBytes(s.memoryLimitBytes)}</div>` : nothing}${sparkline(this.history.memory, seriesColor(1))}</div>
			<div class="kpi"><div class="k">${t(lang, 'network')}</div><div class="s">↓ <b>${formatBytes(s.networkRxBytes)}</b></div><div class="s">↑ <b>${formatBytes(s.networkTxBytes)}</b></div></div>
			<div class="kpi"><div class="k">${t(lang, 'disk')}</div><div class="s">${t(lang, 'read')} <b>${formatBytes(s.blockReadBytes)}</b></div><div class="s">${t(lang, 'written')} <b>${formatBytes(s.blockWriteBytes)}</b></div></div>
			<div class="kpi"><div class="k">${t(lang, 'pids')}</div><div class="v">${s.pids ?? '—'}</div></div>
		</div>`
	}

	private metricsView () {
		const lang = this.lang
		if (!this.opsApi) return html`<div class="muted">${t(lang, 'noOps')}</div>`
		if (this.presets === undefined) return html`<div class="muted">${t(lang, 'loading')}</div>`
		if (!this.presets.length) return html`<div class="muted">${t(lang, 'noData')}</div>`
		const preset = this.preset ?? ''
		return html`<div class="toolbar">
				<select @change=${(e: Event) => { this.preset = (e.target as HTMLSelectElement).value; this.series = undefined; this.loadMetric() }}>
					${this.presets.map(p => html`<option value=${p} ?selected=${p === preset}>${presetTitle(lang, p)}</option>`)}
				</select>
				<select @change=${(e: Event) => { this.range = Number((e.target as HTMLSelectElement).value); this.loadMetric() }}>
					${RANGES.map(r => html`<option value=${r} ?selected=${r === this.range}>${t(lang, 'last')} ${rangeText(r)}</option>`)}
				</select>
				<span class="spacer"></span>
				<button @click=${() => this.loadMetric()}>${t(lang, 'refresh')}</button>
			</div>
			${this.metricError ? html`<div class="error">${this.metricError}</div>` : nothing}
			${this.series === undefined ? html`<div class="muted">${t(lang, 'loading')}</div>` : lineChart(this.series, presetUnit(preset), t(lang, 'noData'), presetTitle(lang, preset))}`
	}

	private overview (s: ServiceStatus) {
		const lang = this.lang
		const needs = missingDependencies(s)
		const container = s.attributes?.container
		return html`<div class="grid2">
			<div class="card"><h4>${t(lang, 'properties')}</h4><dl>
				<dt>id</dt><dd class="mono">${s.id}</dd>
				${s.layer ? html`<dt>${t(lang, 'layer')}</dt><dd>${s.layer}</dd>` : nothing}
				${s.group ? html`<dt>${t(lang, 'group')}</dt><dd>${s.group}</dd>` : nothing}
				${s.criticality ? html`<dt>${t(lang, 'criticality')}</dt><dd>${s.criticality}</dd>` : nothing}
				${s.platform ? html`<dt>${t(lang, 'platform2')}</dt><dd>${s.platform.name} <span class="muted">(${s.platform.adapter})</span></dd>
					<dt>${t(lang, 'workload')}</dt><dd class="mono">${s.workload.name}</dd>` : nothing}
				${container ? html`<dt>${t(lang, 'container')}</dt><dd class="mono">${String(container)}</dd>` : nothing}
			</dl></div>
			<div class="card"><h4>${t(lang, 'dependencies')}</h4>
				${s.dependencies.length ? s.dependencies.map(d => html`<div class="dep">${this.dot(d.state)}<span class="mono">${d.id}</span>
					<span class="muted">${t(lang, d.state)}</span>${d.required ? html`<span class="tag">${t(lang, 'required')}</span>` : nothing}</div>`)
				: html`<div class="muted">${t(lang, 'none')}</div>`}
				${needs.length ? html`<div class="error">${t(lang, 'needs')}: ${needs.join(', ')}</div>` : nothing}
			</div>
			${s.instances?.length ? html`<div class="card full"><h4>${t(lang, 'instances')}</h4>
				<table><thead><tr><th>${t(lang, 'name')}</th><th>${t(lang, 'state')}</th><th>${t(lang, 'health')}</th><th>${t(lang, 'restarts')}</th><th>${t(lang, 'networks')}</th></tr></thead>
				<tbody>${s.instances.map(i => html`<tr><td class="mono nowrap">${i.name}</td><td class="nowrap">${this.dot(i.state === 'running' ? 'running' : i.state === 'exited' ? 'stopped' : 'starting')} ${i.state}</td>
					<td>${i.health ?? '—'}</td><td>${i.restarts}</td><td class="nets">${i.networks.map(n => html`<div><span class="mono">${n.name}</span>${n.address ? html` <span class="muted mono">${n.address}</span>` : nothing}</div>`)}</td></tr>`)}</tbody></table></div>` : nothing}
			${s.ports?.length ? html`<div class="card full"><h4>${t(lang, 'ports')}</h4><div class="ports">${s.ports.map(p => html`<span class="tag"><b class="mono">${p.port}</b>${p.name ? ` ${p.name}` : ''}</span>`)}</div></div>` : nothing}
		</div>`
	}

	private viewOf (s: ServiceStatus) {
		switch (this.view) {
			case 'metrics': return this.metricsView()
			case 'logs': return s.supervised ? this.logView() : html`<div class="muted">${t(this.lang, 'notSupervised')}</div>`
			case 'traces': return html`<ov-traces .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken} .serviceId=${this.serviceId}></ov-traces>`
			default: return this.overview(s)
		}
	}

	override render () {
		const lang = this.lang
		const s = this.service
		if (!this.serviceId) return html`<div class="muted">${t(lang, 'select')}</div>`
		if (!s) {
			return html`${this.error ? html`<div class="error">${this.error}</div>` : html`<div class="muted">${t(lang, 'loading')}</div>`}`
		}
		const state = s.workload.state
		const c = `var(--ov-${state}, ${COLORS[state as State] ?? COLORS.unknown})`
		const views: View[] = ['overview', 'metrics', 'logs', 'traces']
		const tracesOn = !!this.sources?.traces?.length
		return html`
			<div class="hero">
				<div class="title">
					<h2>${s.name}<span class="pill" style="color:${c};background:color-mix(in srgb, ${c} 14%, transparent)">${this.dot(state)}${t(lang, state)}</span></h2>
					${s.description ? html`<div class="sub">${textOf(s.description, lang)}</div>` : nothing}
					<div class="meta">
						${s.layer ? html`<span class="tag">${t(lang, 'layer')} <b>${s.layer}</b></span>` : nothing}
						${s.criticality ? html`<span class="tag">${t(lang, 'criticality')} <b>${s.criticality}</b></span>` : nothing}
						${s.platform ? html`<span class="tag">${s.platform.adapter}</span>` : nothing}
						${s.protected ? html`<span class="tag">${t(lang, 'protected')}</span>` : nothing}
						${s.stoppedOnPurpose ? html`<span class="tag">${t(lang, 'stoppedOnPurpose')}</span>` : nothing}
						${!s.supervised ? html`<span class="tag">${t(lang, 'notSupervised')}</span>` : nothing}
					</div>
				</div>
				<div class="actions">
					${s.supervised ? this.controls(s) : nothing}
					${this.closable ? html`<button class="icon" title=${t(lang, 'close')} @click=${() => this.dispatchEvent(new CustomEvent('ov-close'))}>✕</button>` : nothing}
				</div>
			</div>
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			${this.notice ? html`<div class="notice">${this.notice}</div>` : nothing}
			${this.kpis(s)}
			<nav>${views.filter(v => v !== 'traces' || tracesOn).filter(v => v !== 'metrics' || this.opsApi).map(v => html`<button class=${v === this.view ? 'on' : ''}
				@click=${() => { this.view = v }}>${t(lang, v)}</button>`)}</nav>
			${this.viewOf(s)}
		`
	}
}

if (!customElements.get('ov-node')) customElements.define('ov-node', OvNode)

declare global {
	interface HTMLElementTagNameMap { 'ov-node': OvNode }
}
