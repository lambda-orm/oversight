// <ov-services>: the element a portal includes for its services screen (docs/OVERSIGHT.md §12). Five tabs: Services
// (the list by layer, <ov-status>), Diagram (the graph, <ov-topology>), Current (what each one
// uses now, <ov-resources>), History (a chart per metric, <ov-history>) and Hosts (<ov-hosts>); the service picked in the
// first three opens next to the list (<ov-node>). Properties: api, opsApi (attribute ops-api, the
// `oversight ops` for logs and metrics; without it the platform's logs only), getToken, lang, pollInterval (the list's,
// ms), tab (services | diagram | current | history | hosts; resources, its name until 0.4, is current). Below 900 px wide the detail goes under the list. Events: those of the
// elements, and ov-tab (detail: { tab }).
import { LitElement, css, html, nothing } from 'lit'
import type { TokenSource } from './client.ts'
import { t } from './texts.ts'
import type { ServiceStatus } from './types.ts'
import './ov-status.ts'
import './ov-node.ts'
import './ov-resources.ts'
import './ov-history.ts'
import './ov-hosts.ts'
import './ov-topology.ts'

export type Tab = 'services' | 'diagram' | 'current' | 'history' | 'hosts'
const TABS: Tab[] = ['services', 'diagram', 'current', 'history', 'hosts']

export class OvServices extends LitElement {
	static override properties = {
		api: { type: String },
		opsApi: { type: String, attribute: 'ops-api' },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		tab: { type: String },
		getToken: { attribute: false },
		selected: { state: true }
	}

	api = ''
	opsApi = ''
	lang = 'en'
	pollInterval = 10000
	tab: Tab = 'services'
	getToken?: TokenSource
	selected?: string

	static override styles = css`
		:host { display: block; font: 14px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		nav { display: flex; gap: 4px; border-bottom: 1px solid var(--ov-border, #d9dee4); margin-bottom: 12px; }
		nav button { padding: 6px 14px; border: none; border-bottom: 2px solid transparent; background: transparent; color: var(--ov-muted, #6b7785); font: inherit; cursor: pointer; margin-bottom: -1px; }
		nav button.on { color: var(--ov-fg, #1f2933); border-bottom-color: var(--ov-accent, #2f6fde); font-weight: 600; }
		.wrap { display: grid; grid-template-columns: minmax(0, 1fr); gap: 16px; }
		.wrap.open { grid-template-columns: minmax(0, 0.9fr) minmax(0, 1.25fr); }
		.detail { border-left: 1px solid var(--ov-border, #d9dee4); padding-left: 20px; min-width: 0; }
		@media (max-width: 900px) {
			.wrap.open { grid-template-columns: minmax(0, 1fr); }
			.detail { border-left: none; padding-left: 0; border-top: 1px solid var(--ov-border, #d9dee4); padding-top: 12px; }
		}
	`

	private pick (id: string) { this.selected = id }

	override willUpdate () {
		if ((this.tab as string) === 'resources') this.tab = 'current'
	}

	private list () {
		switch (this.tab) {
			case 'current':
				return html`<ov-resources .api=${this.api} .lang=${this.lang} .pollInterval=${this.pollInterval} .getToken=${this.getToken}
					.selected=${this.selected} @ov-select=${(e: CustomEvent<{ id: string }>) => this.pick(e.detail.id)}></ov-resources>`
			case 'diagram':
				return html`<ov-topology .api=${this.api} .lang=${this.lang} .pollInterval=${this.pollInterval} .getToken=${this.getToken}
					.selected=${this.selected} @ov-select=${(e: CustomEvent<ServiceStatus | undefined>) => { this.selected = e.detail?.id }}></ov-topology>`
			case 'history':
				return html`<ov-history .api=${this.api} .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken}></ov-history>`
			case 'hosts':
				return html`<ov-hosts .api=${this.api} .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken}></ov-hosts>`
			default:
				return html`<ov-status .api=${this.api} .lang=${this.lang} .pollInterval=${this.pollInterval} .getToken=${this.getToken}
					.selected=${this.selected} @ov-select=${(e: CustomEvent<ServiceStatus>) => this.pick(e.detail.id)}></ov-status>`
		}
	}

	override render () {
		const open = !!this.selected && this.tab !== 'hosts' && this.tab !== 'history'
		return html`
			<nav>${TABS.map(tab => html`<button class=${tab === this.tab ? 'on' : ''}
				@click=${() => { this.tab = tab; this.dispatchEvent(new CustomEvent('ov-tab', { detail: { tab } })) }}>${t(this.lang, tab)}</button>`)}</nav>
			<div class="wrap ${open ? 'open' : ''}">
				<div>${this.list()}</div>
				${open ? html`<div class="detail"><ov-node closable .api=${this.api} .opsApi=${this.opsApi} .lang=${this.lang} .getToken=${this.getToken}
					.serviceId=${this.selected} @ov-close=${() => { this.selected = undefined }}
					@ov-action=${() => this.renderRoot.querySelector('ov-status')?.load()}></ov-node></div>` : nothing}
			</div>`
	}
}

if (!customElements.get('ov-services')) customElements.define('ov-services', OvServices)

declare global {
	interface HTMLElementTagNameMap { 'ov-services': OvServices }
}
