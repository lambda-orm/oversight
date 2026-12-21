// <ov-services>: the services of one oversight and, next to the list, the one picked (<ov-status> + <ov-node>), the
// element a portal includes for its services screen (docs/OVERSIGHT.md §12). Properties: api, getToken, lang,
// pollInterval (the list's, ms). Below 900 px wide the detail goes under the list. Events: those of both elements.
import { LitElement, css, html, nothing } from 'lit'
import type { TokenSource } from './client.ts'
import type { ServiceStatus } from './types.ts'
import './ov-status.ts'
import './ov-node.ts'

export class OvServices extends LitElement {
	static override properties = {
		api: { type: String },
		lang: { type: String },
		pollInterval: { type: Number, attribute: 'poll-interval' },
		getToken: { attribute: false },
		selected: { state: true }
	}

	api = ''
	lang = 'en'
	pollInterval = 10000
	getToken?: TokenSource
	selected?: string

	static override styles = css`
		:host { display: block; }
		.wrap { display: grid; grid-template-columns: minmax(0, 1fr); gap: 16px; }
		.wrap.open { grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr); }
		.detail { border-left: 1px solid var(--ov-border, #d9dee4); padding-left: 16px; min-width: 0; }
		@media (max-width: 900px) {
			.wrap.open { grid-template-columns: minmax(0, 1fr); }
			.detail { border-left: none; padding-left: 0; border-top: 1px solid var(--ov-border, #d9dee4); padding-top: 12px; }
		}
	`

	override render () {
		return html`<div class="wrap ${this.selected ? 'open' : ''}">
			<ov-status .api=${this.api} .lang=${this.lang} .pollInterval=${this.pollInterval} .getToken=${this.getToken}
				.selected=${this.selected}
				@ov-select=${(e: CustomEvent<ServiceStatus>) => { this.selected = e.detail.id }}></ov-status>
			${this.selected ? html`<div class="detail"><ov-node closable .api=${this.api} .lang=${this.lang} .getToken=${this.getToken}
				.serviceId=${this.selected} @ov-close=${() => { this.selected = undefined }}
				@ov-action=${() => this.renderRoot.querySelector('ov-status')?.load()}></ov-node></div>` : nothing}
		</div>`
	}
}

if (!customElements.get('ov-services')) customElements.define('ov-services', OvServices)

declare global {
	interface HTMLElementTagNameMap { 'ov-services': OvServices }
}
