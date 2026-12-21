// <ov-hosts>: the hosts (docker) or nodes (kubernetes) of an oversight's platforms (docs/OVERSIGHT.md §6.6, §12): their
// state, system, CPUs and memory, and how much of them the supervised services use now (the sum of their stats; on a
// platform with one host every service runs there, else each instance's host). Properties: api, getToken, lang,
// pollInterval (ms; 0 = never). Events: ov-error.
import { LitElement, css, html, nothing, unsafeCSS } from 'lit'
import { createClient, type OversightError, type TokenSource } from './client.ts'
import { t } from './texts.ts'
import { CHART_STYLES } from './chart.ts'
import { COLORS } from './colors.ts'
import { formatBytes, formatValue } from './format.ts'
import type { AllStats, Hosts } from './types.ts'

export class OvHosts extends LitElement {
	static override properties = {
		api: { type: String },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		getToken: { attribute: false },
		hosts: { state: true },
		stats: { state: true },
		error: { state: true }
	}

	api = ''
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
		const client = createClient(this.api, this.getToken)
		try {
			const [hosts, stats] = await Promise.all([client.hosts(this.abort.signal), client.allStats(this.abort.signal).catch(() => undefined)])
			this.hosts = hosts
			this.stats = stats
			this.error = undefined
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		}
		if (this.pollInterval > 0) this.timer = setTimeout(() => this.load(), this.pollInterval)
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
			${!list.length ? html`<div class="muted">${t(lang, 'noHosts')}</div>` : nothing}
			<div class="cards">${list.map(({ platform, host: h }) => {
				const ready = h.state === 'ready'
				const color = ready ? COLORS.running : h.state === 'notReady' ? COLORS.blocked : COLORS.unknown
				const used = this.stats ? this.usedOn(h.name, perPlatform.get(platform) === 1) : undefined
				const cpuShare = used && h.cpus ? used.cpu / (h.cpus * 100) * 100 : undefined
				const memShare = used && h.memoryBytes ? used.memory / h.memoryBytes * 100 : undefined
				return html`<div class="card">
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
				</div>`
			})}</div>`
	}
}

if (!customElements.get('ov-hosts')) customElements.define('ov-hosts', OvHosts)

declare global {
	interface HTMLElementTagNameMap { 'ov-hosts': OvHosts }
}
