// A small line chart as an SVG template (no library): the series of a metric over time, its scale on the left, the
// times below, one colour per series (--ov-series-1 … --ov-series-6) and a legend when there's more than one.
import { html, nothing, svg } from 'lit'
import { bounds, clock, formatValue, pathOf, seriesNames, type Unit } from './format.ts'
import type { Series } from './types.ts'

const PALETTE = ['#2f6fde', '#2e9b5e', '#d99a1e', '#a35bd6', '#d64545', '#1f9aa8']
export const seriesColor = (i: number) => `var(--ov-series-${(i % PALETTE.length) + 1}, ${PALETTE[i % PALETTE.length]})`

const W = 560
const H = 150
const LEFT = 64
const BOTTOM = 18

export const lineChart = (series: Series[], unit: Unit, empty: string, name = '') => {
	const b = bounds(series)
	if (!b) return html`<div class="muted chart-empty">${empty}</div>`
	const names = seriesNames(series, name)
	const ticks = [b.max, (b.max + b.min) / 2, b.min]
	const times = [b.t0, (b.t0 + b.t1) / 2, b.t1]
	const plotW = W - LEFT
	const plotH = H - BOTTOM
	return html`<div class="chart">
		<svg viewBox="0 0 ${W} ${H}" role="img" aria-label=${name} preserveAspectRatio="none">
			${ticks.map((v, i) => {
				const y = (i / 2) * plotH
				return svg`<line x1=${LEFT} x2=${W} y1=${y} y2=${y} class="grid"></line>
					<text x=${LEFT - 6} y=${Math.min(Math.max(y + 4, 10), plotH)} text-anchor="end" class="axis">${formatValue(v, unit)}</text>`
			})}
			${times.map((t, i) => svg`<text x=${LEFT + (i / 2) * plotW} y=${H - 3} text-anchor=${i === 0 ? 'start' : i === 2 ? 'end' : 'middle'} class="axis">${clock(t)}</text>`)}
			<g transform="translate(${LEFT},0)">
				${series.map((s, i) => svg`<path d=${pathOf(s.points, b, plotW, plotH)} fill="none" stroke=${seriesColor(i)} stroke-width="1.6" vector-effect="non-scaling-stroke">
					<title>${names[i]}: ${formatValue(s.points.at(-1)?.[1], unit)}</title></path>`)}
			</g>
		</svg>
		${series.length > 1 ? html`<div class="legend">${series.slice(0, 12).map((s, i) => html`<span><i style="background:${seriesColor(i)}"></i>${names[i]} <b>${formatValue(s.points.at(-1)?.[1], unit)}</b></span>`)}</div>` : nothing}
	</div>`
}

/** A tiny line of the last samples (no axes), for the current resources */
export const sparkline = (values: number[], color = seriesColor(0)) => {
	if (values.length < 2) return nothing
	const points: [number, number][] = values.map((v, i) => [i, v])
	const b = bounds([{ labels: {}, points }])
	if (!b) return nothing
	return html`<svg class="spark" viewBox="0 0 100 24" preserveAspectRatio="none"><path d=${pathOf(points, b, 100, 24)} fill="none" stroke=${color} stroke-width="1.5" vector-effect="non-scaling-stroke"></path></svg>`
}

export const CHART_STYLES = `
	.chart svg { width: 100%; height: 150px; display: block; overflow: visible; }
	.chart .grid { stroke: var(--ov-border, #d9dee4); stroke-width: 1; vector-effect: non-scaling-stroke; }
	.chart .axis { fill: var(--ov-muted, #6b7785); font-size: 10px; font-family: ui-monospace, monospace; }
	.legend { display: flex; flex-wrap: wrap; gap: 4px 12px; font-size: 12px; margin-top: 4px; }
	.legend i { display: inline-block; width: 10px; height: 3px; margin-right: 4px; vertical-align: middle; }
	.chart-empty { padding: 12px 0; }
	.spark { width: 100px; height: 24px; vertical-align: middle; }
	.bar { height: 6px; border-radius: 3px; background: color-mix(in srgb, var(--ov-fg, #1f2933) 10%, transparent); overflow: hidden; min-width: 60px; }
	.bar > span { display: block; height: 100%; background: var(--ov-accent, #2f6fde); }
`
