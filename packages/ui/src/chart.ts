// A small line chart as an SVG template (no library): the series of a metric over time, its scale on the left, the
// times below, one colour per series (--ov-series-1 … --ov-series-6) and a legend when there's more than one.
import { html, nothing, svg } from 'lit'
import { bounds, clock, formatValue, pathOf, seriesNames, type Unit } from './format.ts'
import type { Series } from './types.ts'

const PALETTE = ['#2f6fde', '#2e9b5e', '#d99a1e', '#a35bd6', '#d64545', '#1f9aa8']
export const seriesColor = (i: number) => `var(--ov-series-${(i % PALETTE.length) + 1}, ${PALETTE[i % PALETTE.length]})`

const W = 1000
const H = 300

/** colors: one per series (else the palette); legend: false when the caller shows its own. The lines are an SVG stretched
 * to the box (their stroke doesn't scale); the scale and the times are HTML, so the text stays sharp at any size. */
export const lineChart = (series: Series[], unit: Unit, empty: string, name = '', options: { colors?: string[], legend?: boolean } = {}) => {
	const colorOf = (i: number) => options.colors?.[i] ?? seriesColor(i)
	const b = bounds(series)
	if (!b) return html`<div class="muted chart-empty">${empty}</div>`
	const names = seriesNames(series, name)
	const ticks = [b.max, (b.max + b.min) / 2, b.min]
	const times = [b.t0, (b.t0 + b.t1) / 2, b.t1]
	return html`<div class="chart">
		<div class="plot">
			<div class="ticks">${ticks.map(v => html`<span>${formatValue(v, unit)}</span>`)}</div>
			<svg viewBox="0 0 ${W} ${H}" role="img" aria-label=${name} preserveAspectRatio="none">
				${[0, H / 2, H].map(y => svg`<line x1="0" x2=${W} y1=${y} y2=${y} class="grid"></line>`)}
				${series.map((s, i) => svg`<path d=${pathOf(s.points, b, W, H)} fill="none" stroke=${colorOf(i)} stroke-width="1.7" vector-effect="non-scaling-stroke">
					<title>${names[i]}: ${formatValue(s.points.at(-1)?.[1], unit)}</title></path>`)}
			</svg>
			<span></span><div class="times">${times.map(t => html`<span>${clock(t)}</span>`)}</div>
		</div>
		${series.length > 1 && options.legend !== false ? html`<div class="legend">${series.slice(0, 12).map((s, i) => html`<span><i style="background:${colorOf(i)}"></i>${names[i]} <b>${formatValue(s.points.at(-1)?.[1], unit)}</b></span>`)}</div>` : nothing}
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
	.chart .plot { display: grid; grid-template-columns: max-content minmax(0, 1fr); grid-template-rows: var(--ov-chart-height, 150px) auto; column-gap: 8px; row-gap: 3px; }
	.chart .ticks { display: flex; flex-direction: column; justify-content: space-between; text-align: right; margin: -6px 0; }
	.chart .ticks span, .chart .times span { color: var(--ov-muted, #6b7785); font-size: 11px; font-family: ui-monospace, monospace; font-variant-numeric: tabular-nums; line-height: 12px; }
	.chart svg { width: 100%; height: 100%; display: block; overflow: visible; }
	.chart .grid { stroke: var(--ov-border, #d9dee4); stroke-width: 1; vector-effect: non-scaling-stroke; }
	.chart .times { display: flex; justify-content: space-between; }
	.legend { display: flex; flex-wrap: wrap; gap: 4px 12px; font-size: 12px; margin-top: 4px; }
	.legend i { display: inline-block; width: 10px; height: 3px; margin-right: 4px; vertical-align: middle; }
	.chart-empty { padding: 12px 0; }
	.spark { width: 100px; height: 24px; vertical-align: middle; }
	.bar { height: 6px; border-radius: 3px; background: color-mix(in srgb, var(--ov-fg, #1f2933) 10%, transparent); overflow: hidden; min-width: 60px; }
	.bar > span { display: block; height: 100%; background: var(--ov-accent, #2f6fde); }
`
