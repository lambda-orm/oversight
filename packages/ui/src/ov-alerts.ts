// <ov-alerts>: the alerts that fire now (docs/OVERSIGHT.md §7.6), read from oversight-ops, which asks the tools of the scenario (Alertmanager,
// Grafana, SigNoz, Netdata, Zabbix): of a service (serviceId, attribute service-id) or of the ones of `view`, read from `api`
// (all, without a view), and then also the ones that are of no known service. It only shows them: they are silenced in their tool.
// Properties: opsApi (attribute ops-api), getToken, lang, serviceId, api, view, pollInterval (attribute poll-interval, ms; 0: none),
// barless: without its own refresh. Events: ov-error, ov-select (detail: { id }).
import { LitElement, css, html, nothing } from 'lit'
import { alertsOf, elapsed } from './alerts.ts'
import { createClient, createOpsClient, type OversightError, type TokenSource } from './client.ts'
import { seesOf } from './text.ts'
import { t, type TextKey } from './texts.ts'
import type { Alert } from './types.ts'

/** The labels that are already told in another way, and the ones Grafana keeps for itself */
const TOLD = new Set(['service.name', 'service_name', 'host.name', 'host_name', 'grafana_folder'])
const told = (label: string) => TOLD.has(label) || /^__.+__$/.test(label)

export class OvAlerts extends LitElement {
	static override properties = {
		opsApi: { type: String, attribute: 'ops-api' },
		lang: { type: String },
		serviceId: { type: String, attribute: 'service-id' },
		getToken: { attribute: false },
		api: { type: String },
		view: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		barless: { type: Boolean },
		own: { state: true },
		loose: { state: true },
		unread: { state: true },
		sources: { state: true },
		error: { state: true }
	}

	opsApi = ''
	lang = 'en'
	serviceId = ''
	getToken?: TokenSource
	/** The oversight whose services are asked for, without a serviceId */
	api = ''
	view?: string
	pollInterval = 30000
	/** The page has the refresh */
	barless = false
	private own?: Alert[]
	/** Of no known service */
	private loose: Alert[] = []
	/** The tools that couldn't be read, and why */
	private unread: Record<string, string> = {}
	/** How many tools there are */
	private sources?: number
	error?: string
	private timer?: ReturnType<typeof setInterval>
	private abort?: AbortController

	static override styles = css`
		:host { display: block; container-type: inline-size; font: 13px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		.bar { display: flex; justify-content: flex-end; margin-bottom: 8px; }
		button { font: inherit; font-size: 12px; color: inherit; background: transparent; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; padding: 4px 9px; cursor: pointer; }
		button:hover { border-color: var(--ov-accent, #2f6fde); }
		.link { border: none; padding: 0; color: var(--ov-accent, #2f6fde); }
		.link:hover { text-decoration: underline; }
		a { color: var(--ov-accent, #2f6fde); }
		h4 { margin: 18px 0 6px; font-size: 13px; font-weight: 600; }
		ul { list-style: none; margin: 0; padding: 0; }
		li { display: grid; grid-template-columns: 82px minmax(0, 1fr) max-content; gap: 2px 12px; padding: 9px 4px; border-bottom: 1px solid color-mix(in srgb, var(--ov-border, #d9dee4) 60%, transparent); }
		li.silenced { opacity: .6; }
		.level { justify-self: start; align-self: start; padding: 0 7px; border-radius: 999px; font-size: 11px; line-height: 19px; color: var(--c); background: color-mix(in srgb, var(--c) 14%, transparent); }
		.critical { --c: var(--ov-blocked, #d64545); }
		.warning { --c: var(--ov-degraded, #b7791f); }
		.info { --c: var(--ov-muted, #6b7785); }
		.name { font-weight: 600; overflow-wrap: anywhere; }
		.since, .muted { color: var(--ov-muted, #6b7785); }
		.since { font-size: 12px; font-variant-numeric: tabular-nums; }
		.more { grid-column: 2 / -1; overflow-wrap: anywhere; }
		.facts { grid-column: 2 / -1; display: flex; flex-wrap: wrap; gap: 2px 14px; font-size: 12px; color: var(--ov-muted, #6b7785); }
		.labels { font-family: ui-monospace, monospace; font-size: 11.5px; overflow-wrap: anywhere; }
		.error { padding: 8px 10px; border: 1px solid var(--ov-blocked, #d64545); border-radius: 6px; color: var(--ov-blocked, #d64545); margin-bottom: 8px; }
		@container (max-width: 480px) {
			li { grid-template-columns: minmax(0, 1fr) max-content; }
			.level { grid-column: 1 / -1; }
			.more, .facts { grid-column: 1 / -1; }
		}
	`

	override connectedCallback () {
		super.connectedCallback()
		this.load()
		this.poll()
	}

	override disconnectedCallback () {
		super.disconnectedCallback()
		clearInterval(this.timer)
		this.abort?.abort()
	}

	override updated (changed: Map<string, unknown>) {
		if (['serviceId', 'api', 'opsApi', 'view'].some(p => changed.has(p) && changed.get(p) !== undefined)) {
			this.own = undefined
			this.load()
		}
		if (changed.has('pollInterval') && changed.get('pollInterval') !== undefined) this.poll()
	}

	private poll () {
		clearInterval(this.timer)
		// a page nobody looks at asks for nothing
		if (this.pollInterval > 0) this.timer = setInterval(() => { if (!document.hidden) this.load() }, this.pollInterval)
	}

	/** Reads them again */
	async load () {
		if (!this.opsApi) return
		this.abort?.abort()
		const { signal } = this.abort = new AbortController()
		try {
			const ops = createOpsClient(this.opsApi, this.getToken)
			this.sources ??= (await ops.sources(signal)).alerts?.length ?? 0
			if (!this.sources) return
			const [found, status] = await Promise.all([
				ops.alerts(this.serviceId ? [this.serviceId] : undefined, signal),
				!this.serviceId && this.api && this.view ? createClient(this.api, this.getToken).status(signal, this.view) : undefined
			])
			const { own, loose } = alertsOf(found.alerts, status && new Set(status.services.filter(s => seesOf(s, 'alerts')).map(s => s.id)))
			this.own = own
			this.loose = this.serviceId ? [] : loose
			this.unread = found.errors
			this.error = undefined
		} catch (e) {
			if ((e as Error).name === 'AbortError') return
			this.error = (e as Error).message
			this.dispatchEvent(new CustomEvent('ov-error', { detail: { message: this.error, status: (e as OversightError).status } }))
		}
	}

	private item (a: Alert) {
		const L = this.lang
		const labels = Object.entries(a.labels).filter(([k]) => !told(k))
		const pick = () => this.dispatchEvent(new CustomEvent('ov-select', { detail: { id: a.serviceId } }))
		return html`<li class=${a.silenced ? 'silenced' : ''}>
			<span class="level ${a.level}" title=${a.severity ?? ''}>${t(L, `level_${a.level}` as TextKey)}</span>
			<span class="name">${a.name}</span>
			<span class="since" title=${new Date(a.since).toLocaleString(L)}>${elapsed(a.since)}</span>
			${a.summary ? html`<div class="more">${a.summary}</div>` : nothing}
			<div class="facts">
				${a.serviceId && !this.serviceId ? html`<button type="button" class="link" title=${a.serviceId} @click=${pick}>${a.serviceId.split('/').at(-1)}</button>` : nothing}
				${a.host ? html`<span>${t(L, 'host')} ${a.host}</span>` : nothing}
				<span>${a.source}</span>
				${a.silenced ? html`<span>${t(L, 'silenced')}</span>` : nothing}
				${a.url && /^https?:\/\//.test(a.url) ? html`<a href=${a.url} target="_blank" rel="noopener noreferrer">${t(L, 'moreAbout')}</a>` : nothing}
				${labels.length ? html`<span class="labels">${labels.map(([k, v]) => `${k}=${v}`).join('  ')}</span>` : nothing}
			</div></li>`
	}

	override render () {
		const L = this.lang
		if (!this.opsApi) return html`<p class="muted">${t(L, 'noOps')}</p>`
		const unread = Object.entries(this.unread)
		return html`${this.barless ? nothing : html`<div class="bar"><button type="button" @click=${() => this.load()}>${t(L, 'refresh')}</button></div>`}
			${this.error ? html`<div class="error" role="alert">${this.error}</div>` : nothing}
			${unread.map(([name, why]) => html`<div class="error" role="alert"><b>${name}</b>: ${why}</div>`)}
			${this.sources === 0
				? html`<p class="muted">${t(L, 'noAlertsSource')}</p>`
				: !this.own
					? this.error ? nothing : html`<p class="muted">${t(L, 'loading')}</p>`
					// that nothing fires is only known if all of them were read
					: this.own.length ? html`<ul>${this.own.map(a => this.item(a))}</ul>` : unread.length ? nothing : html`<p class="muted">${t(L, 'noAlerts')}</p>`}
			${this.loose.length ? html`<h4>${t(L, 'looseAlerts')}</h4><ul>${this.loose.map(a => this.item(a))}</ul>` : nothing}`
	}
}

if (!customElements.get('ov-alerts')) customElements.define('ov-alerts', OvAlerts)

declare global {
	interface HTMLElementTagNameMap { 'ov-alerts': OvAlerts }
}
