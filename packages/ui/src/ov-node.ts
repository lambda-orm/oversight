// <ov-node>: one service of an oversight (docs/OVERSIGHT.md §12): its state, instances, dependencies and ports, the
// controls this caller may use (start / stop / restart, each confirmed; what it can't do says why), what it uses now
// (the platform's stats, with the last samples), its metrics and its logs — the platform's, or a telemetry backend's
// when opsApi points at an `oversight ops` (the default source of the scenario is picked).
// Properties: api, opsApi (attribute ops-api), getToken, lang, serviceId (attribute service-id), pollInterval (ms, the
// service and its stats; 0 = never).
// Events: ov-action (detail: { id, action }) after a control succeeds, ov-error (detail: { message, status }),
// ov-close (the close button, shown with the `closable` attribute).
import { LitElement, css, html, nothing, unsafeCSS } from 'lit'
import { createClient, createOpsClient, type Action, type OversightError, type TokenSource } from './client.ts'
import { missingDependencies, textOf } from './text.ts'
import { t } from './texts.ts'
import { COLORS } from './colors.ts'
import { CHART_STYLES, lineChart, seriesColor, sparkline } from './chart.ts'
import { formatBytes, formatValue, presetUnit, totalOf } from './format.ts'
import type { InstanceStats, LogLine, Series, ServiceStatus, State, TelemetryLog, TelemetrySources } from './types.ts'

const ACTIONS: Action[] = ['start', 'restart', 'stop']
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
		metricError: { state: true }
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
	private history: { cpu: number[], memory: number[] } = { cpu: [], memory: [] }
	private timer?: ReturnType<typeof setTimeout>
	private logTimer?: ReturnType<typeof setTimeout>
	private abort?: AbortController

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		header { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-bottom: 8px; }
		.name { font-weight: 600; font-size: 16px; font-family: ui-monospace, monospace; }
		.muted { color: var(--ov-muted, #6b7785); }
		.chip { display: inline-flex; align-items: center; gap: 4px; padding: 1px 8px; border-radius: 999px; border: 1px solid var(--ov-border, #d9dee4); font-size: 12px; }
		.dot { width: 8px; height: 8px; border-radius: 50%; display: inline-block; flex: none; }
		.spacer { flex: 1; }
		.controls { display: flex; gap: 6px; flex-wrap: wrap; margin: 10px 0; align-items: center; }
		button, select { padding: 5px 10px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; background: transparent; color: inherit; font: inherit; cursor: pointer; }
		button:hover:not([disabled]) { border-color: var(--ov-accent, #2f6fde); }
		button[disabled] { opacity: .45; cursor: not-allowed; }
		button.danger { border-color: var(--ov-blocked, #d64545); color: var(--ov-blocked, #d64545); }
		button.primary { background: var(--ov-accent, #2f6fde); border-color: var(--ov-accent, #2f6fde); color: #fff; }
		h3 { margin: 14px 0 6px; font-size: 12px; text-transform: uppercase; letter-spacing: .04em; color: var(--ov-muted, #6b7785); display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
		table { width: 100%; border-collapse: collapse; }
		td, th { text-align: left; padding: 4px 8px; border-bottom: 1px solid var(--ov-border, #d9dee4); vertical-align: top; font-size: 13px; }
		th { font-weight: 500; font-size: 12px; color: var(--ov-muted, #6b7785); }
		.mono { font-family: ui-monospace, monospace; font-size: 12px; }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin: 8px 0; }
		.notice { padding: 6px 10px; border-radius: 6px; background: color-mix(in srgb, var(--ov-running, #2e9b5e) 12%, transparent); margin: 8px 0; }
		dl { display: grid; grid-template-columns: max-content 1fr; gap: 2px 12px; margin: 0; font-size: 13px; }
		dt { color: var(--ov-muted, #6b7785); }
		dd { margin: 0; }
		pre { margin: 0; max-height: 420px; overflow: auto; padding: 8px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; font: 12px/1.45 ui-monospace, monospace; white-space: pre-wrap; word-break: break-all; background: color-mix(in srgb, var(--ov-fg, #1f2933) 3%, transparent); }
		.err { color: var(--ov-blocked, #d64545); }
		.time { color: var(--ov-muted, #6b7785); }
		label { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; text-transform: none; letter-spacing: 0; color: inherit; }
		.warn { color: var(--ov-degraded, #d99a1e); }
		h3 input { padding: 4px 8px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; background: transparent; color: inherit; font: inherit; text-transform: none; letter-spacing: 0; min-width: 120px; }
		.stats { display: grid; grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); gap: 8px; }
		.stat { border: 1px solid var(--ov-border, #d9dee4); border-radius: 8px; padding: 6px 10px; }
		.stat .k { font-size: 11px; color: var(--ov-muted, #6b7785); text-transform: uppercase; letter-spacing: .04em; }
		.stat .v { font-size: 16px; font-weight: 600; font-variant-numeric: tabular-nums; }
		.stat .s { font-size: 12px; color: var(--ov-muted, #6b7785); }
		${unsafeCSS(CHART_STYLES)}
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
			return html`<div class="controls">
				<span>${t(lang, a)} <b class="mono">${s.id}</b>?</span>
				<button class=${a === 'stop' ? 'danger' : 'primary'} @click=${() => this.run(a)}>${t(lang, 'confirm')}</button>
				<button @click=${() => { this.pending = undefined }}>${t(lang, 'cancel')}</button>
			</div>`
		}
		return html`<div class="controls">${ACTIONS.map(a => {
			const can = s.capabilities.includes(a)
			const why = s.unavailable[a]
			return html`<button class=${a === 'stop' ? 'danger' : ''} ?disabled=${!can || this.busy} title=${can ? t(lang, a) : why ?? ''}
				@click=${() => { this.pending = a }}>${t(lang, a)}</button>`
		})}</div>`
	}

	private logView () {
		const lang = this.lang
		const telemetry = !!this.logSource
		const many = new Set((this.logs ?? []).map(l => l.instance)).size > 1
		const lines = telemetry ? this.tlogs : this.logs
		const sources = this.sources?.logs ?? []
		return html`
			<h3>${t(lang, 'logs')}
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
				<button @click=${() => this.loadLogs()}>${t(lang, 'refresh')}</button>
			</h3>
			${this.logsError ? html`<div class="error">${this.logsError}</div>` : nothing}
			${lines === undefined ? html`<div class="muted">${t(lang, 'loading')}</div>`
				: !lines.length ? html`<div class="muted">${t(lang, 'noLogs')}</div>`
				: telemetry ? html`<pre>${(this.tlogs ?? []).map(l => html`<span class=${severityClass(l.severity)}><span class="time">${localTime(l.time)} </span>${l.severity ? html`<span class="time">${l.severity.toUpperCase().padEnd(5)} </span>` : nothing}${l.text}${l.traceId ? html` <span class="time">trace=${l.traceId}</span>` : nothing}
</span>`)}</pre>`
				: html`<pre>${(this.logs ?? []).map(l => html`<span class=${l.stream === 'stderr' ? 'err' : ''}>${l.time ? html`<span class="time">${localTime(l.time)} </span>` : nothing}${many ? html`<span class="time">${l.instance} </span>` : nothing}${l.text}
</span>`)}</pre>`}`
	}

	private resourcesView () {
		const lang = this.lang
		if (this.stats === undefined) return nothing
		const head = html`<h3>${t(lang, 'resources')}</h3>`
		if (this.statsError) return html`${head}<div class="error">${this.statsError}</div>`
		if (!this.stats.length) return html`${head}<div class="muted">${t(lang, 'notRunning')}</div>`
		const s = totalOf(this.stats)
		const share = s.memoryBytes != null && s.memoryLimitBytes ? s.memoryBytes / s.memoryLimitBytes * 100 : undefined
		return html`${head}<div class="stats">
			<div class="stat"><div class="k">${t(lang, 'cpu')}</div><div class="v">${formatValue(s.cpuPercent, 'percent')}</div>${sparkline(this.history.cpu, seriesColor(0))}</div>
			<div class="stat"><div class="k">${t(lang, 'memory')}</div><div class="v">${formatBytes(s.memoryBytes)}</div>
				<div class="s">${share !== undefined ? html`${share.toFixed(1)} % ${t(lang, 'of')} ${formatBytes(s.memoryLimitBytes)}` : nothing}</div>${sparkline(this.history.memory, seriesColor(1))}</div>
			<div class="stat"><div class="k">${t(lang, 'network')}</div><div class="s">${t(lang, 'received')} <b>${formatBytes(s.networkRxBytes)}</b></div><div class="s">${t(lang, 'sent')} <b>${formatBytes(s.networkTxBytes)}</b></div></div>
			<div class="stat"><div class="k">${t(lang, 'disk')}</div><div class="s">${t(lang, 'read')} <b>${formatBytes(s.blockReadBytes)}</b></div><div class="s">${t(lang, 'written')} <b>${formatBytes(s.blockWriteBytes)}</b></div></div>
			<div class="stat"><div class="k">${t(lang, 'pids')}</div><div class="v">${s.pids ?? '—'}</div></div>
		</div>`
	}

	private metricsView () {
		const lang = this.lang
		if (!this.presets?.length) return nothing
		const preset = this.preset ?? ''
		return html`<h3>${t(lang, 'metrics')}
				<select @change=${(e: Event) => { this.preset = (e.target as HTMLSelectElement).value; this.series = undefined; this.loadMetric() }}>
					${this.presets.map(p => html`<option value=${p} ?selected=${p === preset}>${p}</option>`)}
				</select>
				<select @change=${(e: Event) => { this.range = Number((e.target as HTMLSelectElement).value); this.loadMetric() }}>
					${RANGES.map(r => html`<option value=${r} ?selected=${r === this.range}>${t(lang, 'last')} ${rangeText(r)}</option>`)}
				</select>
				<button @click=${() => this.loadMetric()}>${t(lang, 'refresh')}</button>
			</h3>
			${this.metricError ? html`<div class="error">${this.metricError}</div>` : nothing}
			${this.series === undefined ? html`<div class="muted">${t(lang, 'loading')}</div>` : lineChart(this.series, presetUnit(preset), t(lang, 'noData'), preset)}`
	}

	override render () {
		const lang = this.lang
		const s = this.service
		if (!this.serviceId) return html`<div class="muted">${t(lang, 'select')}</div>`
		if (!s) {
			return html`${this.error ? html`<div class="error">${this.error}</div>` : html`<div class="muted">${t(lang, 'loading')}</div>`}`
		}
		const needs = missingDependencies(s)
		const container = s.attributes?.container
		return html`
			<header>
				<span class="name">${s.name}</span>
				<span class="chip">${this.dot(s.workload.state)}${t(lang, s.workload.state)}</span>
				${s.workload.health ? html`<span class="chip">${s.workload.health}</span>` : nothing}
				${s.protected ? html`<span class="chip">${t(lang, 'protected')}</span>` : nothing}
				${s.stoppedOnPurpose ? html`<span class="chip">${t(lang, 'stoppedOnPurpose')}</span>` : nothing}
				<span class="spacer"></span>
				${this.closable ? html`<button @click=${() => this.dispatchEvent(new CustomEvent('ov-close'))}>${t(lang, 'close')}</button>` : nothing}
			</header>
			${s.description ? html`<div class="muted">${textOf(s.description, lang)}</div>` : nothing}
			${this.error ? html`<div class="error">${this.error}</div>` : nothing}
			${this.notice ? html`<div class="notice">${this.notice}</div>` : nothing}
			${s.supervised ? this.controls(s) : nothing}
			<dl>
				<dt>id</dt><dd class="mono">${s.id}</dd>
				${s.layer ? html`<dt>${t(lang, 'layer')}</dt><dd>${s.layer}</dd>` : nothing}
				${s.group ? html`<dt>${t(lang, 'group')}</dt><dd>${s.group}</dd>` : nothing}
				${s.criticality ? html`<dt>${t(lang, 'criticality')}</dt><dd>${s.criticality}</dd>` : nothing}
				${s.platform ? html`<dt>${t(lang, 'platform2')}</dt><dd>${s.platform.name} (${s.platform.adapter}) · <span class="mono">${s.workload.name}</span>${container ? html` · <span class="mono">${String(container)}</span>` : nothing}</dd>` : nothing}
				<dt>${t(lang, 'replicas')}</dt><dd>${s.workload.replicas.ready}/${s.workload.replicas.current}</dd>
			</dl>
			${s.supervised ? this.resourcesView() : nothing}
			${this.metricsView()}
			${s.instances?.length ? html`<h3>${t(lang, 'instances')}</h3>
				<table><thead><tr><th>${t(lang, 'service')}</th><th>${t(lang, 'state')}</th><th>${t(lang, 'health')}</th><th>${t(lang, 'restarts')}</th><th>${t(lang, 'networks')}</th></tr></thead>
				<tbody>${s.instances.map(i => html`<tr><td class="mono">${i.name}</td><td>${this.dot(i.state === 'running' ? 'running' : i.state === 'exited' ? 'stopped' : 'starting')} ${i.state}</td>
					<td>${i.health ?? '—'}</td><td>${i.restarts}</td><td class="mono">${i.networks.map(n => `${n.name}${n.address ? ` ${n.address}` : ''}`).join(', ')}</td></tr>`)}</tbody></table>` : nothing}
			<h3>${t(lang, 'dependencies')}</h3>
			${s.dependencies.length ? html`<table><tbody>${s.dependencies.map(d => html`<tr><td class="mono">${d.id}</td><td>${this.dot(d.state)} ${t(lang, d.state)}</td><td class="muted">${d.required ? t(lang, 'required') : ''}</td></tr>`)}</tbody></table>`
				: html`<div class="muted">${t(lang, 'none')}</div>`}
			${needs.length ? html`<div class="error">${t(lang, 'needs')}: ${needs.join(', ')}</div>` : nothing}
			${s.ports?.length ? html`<h3>${t(lang, 'ports')}</h3><div class="mono">${s.ports.map(p => `${p.port}${p.name ? ` ${p.name}` : ''}`).join(' · ')}</div>` : nothing}
			${s.supervised ? this.logView() : nothing}
		`
	}
}

if (!customElements.get('ov-node')) customElements.define('ov-node', OvNode)

declare global {
	interface HTMLElementTagNameMap { 'ov-node': OvNode }
}
