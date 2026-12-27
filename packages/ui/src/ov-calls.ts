// <ov-calls>: who calls whom in some traces (docs/OVERSIGHT.md §12): a box per service, or per what one calls, and a link per
// call with how many and their average time; with errors, in red. One that called without sending its span is a dashed
// box. Properties: calls, lang, colorOf (the colour of a service, by its name), picked (the call marked). Events:
// ov-call (detail: the Call, or undefined to leave it), ov-select (detail: { id }, a service of the domain).
import { LitElement, css, html, nothing, svg } from 'lit'
import { seriesColor } from './chart.ts'
import { mapOf, NODE, partyKey, type CallEdge, type CallNode } from './calls.ts'
import { t } from './texts.ts'
import { formatDuration } from './traces.ts'
import type { Call } from './types.ts'

export const sameCall = (a: Call | undefined, b: Call | undefined) =>
	!!a && !!b && partyKey(a.from) === partyKey(b.from) && partyKey(a.to) === partyKey(b.to)

export class OvCalls extends LitElement {
	static override properties = {
		calls: { attribute: false },
		lang: { type: String },
		colorOf: { attribute: false },
		picked: { attribute: false }
	}

	calls: Call[] = []
	lang = 'en'
	colorOf: (name: string) => string = () => seriesColor(0)
	picked?: Call

	static override styles = css`
		:host { display: block; overflow-x: auto; font: 13px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); }
		svg { display: block; width: 100%; }
		text { fill: currentColor; font-size: 12.5px; }
		.node rect { fill: var(--ov-bg, #fff); stroke: var(--ov-border, #d9dee4); stroke-width: 1.4; }
		.node.nobody rect { stroke-dasharray: 4 3; }
		.node.nobody text { fill: var(--ov-muted, #6b7785); font-size: 11.5px; }
		.node.link { cursor: pointer; }
		.node.link:hover rect { stroke: var(--ov-accent, #2f6fde); }
		.call { cursor: pointer; outline: none; }
		.call .hit { stroke: transparent; stroke-width: 16; fill: none; }
		.call .line { stroke: var(--ov-muted, #6b7785); stroke-width: 1.5; fill: none; }
		.call.err .line { stroke: var(--ov-blocked, #d64545); }
		.call:hover .line, .call:focus-visible .line, .call.on .line { stroke: var(--ov-accent, #2f6fde); stroke-width: 2.4; }
		.call text { font-size: 11px; font-variant-numeric: tabular-nums; paint-order: stroke; stroke: var(--ov-bg, #fff); stroke-width: 4px; stroke-linejoin: round; }
		.call.err text { fill: var(--ov-blocked, #d64545); }
		marker path { fill: var(--ov-muted, #6b7785); }
	`

	private node (n: CallNode) {
		const { id, name } = n.party
		const label = name ?? t(this.lang, 'unknownCaller')
		const cut = label.length > (name ? 18 : 24) ? `${label.slice(0, 17)}…` : label
		const pick = () => { if (id) this.dispatchEvent(new CustomEvent('ov-select', { detail: { id } })) }
		return svg`<g class="node ${name ? '' : 'nobody'} ${id ? 'link' : ''}" transform="translate(${n.x},${n.y})" @click=${pick}>
			<title>${name ? id ?? name : t(this.lang, 'unknownCallerHint')}</title>
			<rect width=${NODE.width} height=${NODE.height} rx="7"></rect>
			${name ? svg`<rect x="9" y="12" width="10" height="10" rx="2" style="fill:${this.colorOf(name)};stroke:none"></rect>` : nothing}
			<text x=${name ? 26 : 10} y="21.5">${cut}</text></g>`
	}

	private call (e: CallEdge) {
		const { count, errors, totalMs, maxMs } = e.call
		const L = this.lang
		const text = `${count} · ${formatDuration(totalMs / count)}${errors ? ` · ${errors} ${t(L, 'errorsShort')}` : ''}`
		const title = `${e.from.party.name ?? t(L, 'unknownCaller')} → ${e.to.party.name}: ${count} ${t(L, 'calls')}, ${t(L, 'average')} ${formatDuration(totalMs / count)}, ${t(L, 'maximum')} ${formatDuration(maxMs)}${errors ? `, ${errors} ${t(L, 'errorsShort')}` : ''}`
		const on = sameCall(e.call, this.picked)
		const pick = () => this.dispatchEvent(new CustomEvent('ov-call', { detail: on ? undefined : e.call }))
		return svg`<g class="call ${errors ? 'err' : ''} ${on ? 'on' : ''}" role="button" tabindex="0" aria-label=${title} aria-pressed=${on ? 'true' : 'false'}
			@click=${pick} @keydown=${(k: KeyboardEvent) => { if (k.key === 'Enter' || k.key === ' ') { k.preventDefault(); pick() } }}>
			<title>${title}</title><path class="hit" d=${e.path}></path><path class="line" d=${e.path} marker-end="url(#to)"></path>
			<text x=${e.labelX} y=${e.labelY - 6} text-anchor="middle">${text}</text></g>`
	}

	override render () {
		if (!this.calls.length) return nothing
		const map = mapOf(this.calls)
		return html`<svg style="min-width:${map.width}px" height=${map.height} viewBox="0 0 ${map.width} ${map.height}">
			<defs><marker id="to" viewBox="0 0 8 8" refX="7.5" refY="4" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0 L8,4 L0,8 z"></path></marker></defs>
			${map.edges.map(e => this.call(e))}${map.nodes.map(n => this.node(n))}</svg>`
	}
}

if (!customElements.get('ov-calls')) customElements.define('ov-calls', OvCalls)

declare global {
	interface HTMLElementTagNameMap { 'ov-calls': OvCalls }
}
