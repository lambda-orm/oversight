// The links to the tools of telemetry (Grafana, Kibana…), as every panel shows them: each opens in a tab of its own.
import { html, nothing } from 'lit'
import { icon } from './icons.ts'
import { t } from './texts.ts'
import type { Signal, ToolLink } from './types.ts'

/** The ones of a signal; only an address of the web is opened */
export const linksOf = (links: ToolLink[] | undefined, signal: Signal) =>
	(links ?? []).filter(l => l.signal === signal && /^https?:\/\//i.test(l.url))

const anchor = (l: ToolLink, title: string) => html`<a href=${l.url} target="_blank" rel="noopener noreferrer" title=${title}>${l.tool}${icon('external', 12)}</a>`

/** Beside the filters of a signal */
export const toolLinks = (links: ToolLink[] | undefined, signal: Signal, lang: string) => {
	const all = linksOf(links, signal)
	return all.length ? all.map(l => anchor(l, `${t(lang, 'openIn')} ${l.tool}`)) : nothing
}

/** Every signal with its tools, for a summary */
export const allToolLinks = (links: ToolLink[] | undefined, lang: string) => {
	const rows = (['metrics', 'logs', 'traces'] as const).map(s => [s, linksOf(links, s)] as const).filter(([, l]) => l.length)
	return rows.length ? html`<section><h3>${t(lang, 'openIn')}</h3><dl>${rows.map(([s, all]) => html`<dt>${t(lang, s)}</dt>
		<dd class="chips">${all.map(l => anchor(l, `${t(lang, 'openIn')} ${l.tool}: ${t(lang, s)}`))}</dd>`)}</dl></section>` : nothing
}
