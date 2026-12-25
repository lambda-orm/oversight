// <ov-chart>: one metric of several services over time, in the form that suits it (docs/OVERSIGHT.md §12): stacked areas,
// stacked columns, lines, or a band per service. The pointer (or ← → with the focus) shows every value at a time; the
// table below, the last value, the average and the maximum. Properties: preset, series (each labelled `service`), colorOf
// and dashed (of a service), from and to (the times of every chart of the screen, unix seconds), lang. No legend: whoever
// uses it shows the services with their colours.
import { LitElement, css, html, nothing, svg } from 'lit'
import { formatValue, presetUnit } from './format.ts'
import { align, byService, chartForm, condense, niceTop, runs, stack, summary, type Frame, type Row } from './history.ts'
import { presetTitle, t } from './texts.ts'
import type { Series } from './types.ts'

const W = 1000
const H = 300
const COLUMNS = 40
const IN_TOOLTIP = 14

export class OvChart extends LitElement {
	static override properties = {
		preset: { type: String },
		series: { attribute: false },
		colorOf: { attribute: false },
		dashed: { attribute: false },
		from: { type: Number },
		to: { type: Number },
		lang: { type: String },
		at: { state: true }
	}

	preset = ''
	series: Series[] = []
	colorOf: (service: string) => string = () => 'currentColor'
	dashed: (service: string) => boolean = () => false
	from = 0
	to = 0
	lang = 'en'
	at?: number
	private frame: Frame = { times: [], rows: [] }

	static override styles = css`
		:host { display: block; font: 13px/1.4 var(--ov-font, system-ui, sans-serif); color: var(--ov-fg, #1f2933); min-width: 0; }
		.muted { color: var(--ov-muted, #6b7785); }
		.empty { padding: 12px 0; }
		.plot { display: grid; grid-template-columns: max-content minmax(0, 1fr); grid-template-rows: var(--ov-chart-height, 190px) auto; gap: 4px 8px; }
		.ticks { display: flex; flex-direction: column; justify-content: space-between; text-align: right; margin: -6px 0; }
		.ticks span, .times span { color: var(--ov-muted, #6b7785); font-size: 11px; line-height: 12px; font-variant-numeric: tabular-nums; white-space: nowrap; }
		.times { display: flex; justify-content: space-between; grid-column: 2; }
		.area { position: relative; min-width: 0; outline: none; }
		.area:focus-visible { box-shadow: 0 0 0 2px var(--ov-accent, #2f6fde); border-radius: 2px; }
		svg { position: absolute; inset: 0; width: 100%; height: 100%; }
		.grid { stroke: var(--ov-border, #d9dee4); vector-effect: non-scaling-stroke; }
		.line { fill: none; stroke-width: 2; stroke-linejoin: round; stroke-linecap: round; vector-effect: non-scaling-stroke; }
		.cross { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--ov-muted, #6b7785); pointer-events: none; }
		.tip { position: absolute; top: 4px; z-index: 5; pointer-events: none; min-width: 150px; max-width: 280px; padding: 6px 9px; border: 1px solid var(--ov-border, #d9dee4); border-radius: 6px; background: var(--ov-bg, #fff); box-shadow: 0 4px 14px rgb(0 0 0 / .18); font-size: 12px; }
		.tip div { display: flex; align-items: center; gap: 6px; white-space: nowrap; }
		.tip b { font-variant-numeric: tabular-nums; min-width: 62px; text-align: right; }
		.tip .name { overflow: hidden; text-overflow: ellipsis; color: var(--ov-muted, #6b7785); }
		.key { width: 10px; height: 3px; border-radius: 1px; flex: none; }
		.bands { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 6px 10px; align-items: center; font-size: 12px; }
		.band { position: relative; height: 14px; }
		.band i { position: absolute; top: 0; bottom: 0; border-radius: 3px; }
		.band i.down { background: repeating-linear-gradient(45deg, var(--ov-blocked, #d64545) 0 4px, transparent 4px 7px); outline: 1px solid var(--ov-blocked, #d64545); outline-offset: -1px; }
		details { margin-top: 6px; font-size: 12px; }
		summary { cursor: pointer; color: var(--ov-muted, #6b7785); }
		table { width: 100%; border-collapse: collapse; margin-top: 4px; }
		th, td { padding: 2px 6px; text-align: right; font-variant-numeric: tabular-nums; border-bottom: 1px solid var(--ov-border, #d9dee4); }
		th { font-weight: 500; color: var(--ov-muted, #6b7785); }
		th:first-child, td:first-child { text-align: left; }
		td .key { display: inline-block; margin-right: 6px; vertical-align: middle; }
	`

	override willUpdate (changed: Map<string, unknown>) {
		if (!changed.has('series') && !changed.has('preset')) return
		const all = align(this.series)
		const form = chartForm(this.preset)
		this.frame = form === 'line' ? all : byService(all, form === 'state' ? 'max' : 'sum')
		if (form === 'columns') this.frame = condense(this.frame, COLUMNS)
		if (this.at !== undefined && this.at >= this.frame.times.length) this.at = undefined
	}

	/** Where a time is, from 0 to 1 */
	private x (time: number) { return this.to > this.from ? (time - this.from) / (this.to - this.from) : 0 }

	private name (row: Row) { return `${row.service.split('/').slice(1).join('/') || row.service}${row.detail ? ` · ${row.detail}` : ''}` }

	private move (e: PointerEvent) {
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect()
		const time = this.from + (e.clientX - box.left) / box.width * (this.to - this.from)
		const { times } = this.frame
		let nearest = 0
		times.forEach((v, i) => { if (Math.abs(v - time) < Math.abs(times[nearest] - time)) nearest = i })
		this.at = nearest
	}

	private key (e: KeyboardEvent) {
		const last = this.frame.times.length - 1
		if (e.key === 'ArrowLeft') this.at = Math.max(0, (this.at ?? last + 1) - 1)
		else if (e.key === 'ArrowRight') this.at = Math.min(last, (this.at ?? -1) + 1)
		else if (e.key === 'Escape') this.at = undefined
		else return
		e.preventDefault()
	}

	private clock (time: number, seconds = false) {
		const long = this.to - this.from > 86400
		return new Date(time * 1000).toLocaleString(this.lang, { ...(long ? { day: '2-digit', month: '2-digit' } : {}), hour: '2-digit', minute: '2-digit', ...(seconds && !long ? { second: '2-digit' } : {}), hour12: false })
	}

	private marks (form: 'area' | 'columns' | 'line', top: number) {
		const { times, rows } = this.frame
		const x = times.map(v => this.x(v) * W)
		const y = (v: number) => H - v / top * H
		if (form === 'line') return rows.map(row => svg`<path class="line" stroke=${this.colorOf(row.service)} stroke-dasharray=${this.dashed(row.service) ? '5 4' : 'none'} d=${this.path(row.values, x, y)}></path>`)
		const stacks = stack(rows)
		if (form === 'columns') {
			const slot = times.length > 1 ? x[1] - x[0] : W / COLUMNS
			const width = Math.min(slot * 0.75, W / 20)
			return rows.map((row, r) => svg`<g fill=${this.colorOf(row.service)}>${stacks[r].map(([from, to], i) => to > from
				? svg`<rect x=${(Math.min(W - width, Math.max(0, x[i] - width / 2))).toFixed(1)} y=${y(to).toFixed(1)} width=${width.toFixed(1)} height=${(y(from) - y(to)).toFixed(1)}></rect>` : nothing)}</g>`)
		}
		// a time without data has no area: each stretch with some data is drawn by itself
		const stretches: [number, number][] = []
		times.forEach((_, i) => {
			if (rows.every(r => r.values[i] === null)) return
			const last = stretches.at(-1)
			if (last && last[1] === i) last[1] = i + 1; else stretches.push([i, i + 1])
		})
		return rows.map((row, r) => {
			const color = this.colorOf(row.service)
			return stretches.map(([a, b]) => {
				const upper = stacks[r].slice(a, b).map(([, to], i) => `${x[a + i].toFixed(1)},${y(to).toFixed(1)}`)
				const lower = stacks[r].slice(a, b).map(([from], i) => `${x[a + i].toFixed(1)},${y(from).toFixed(1)}`).reverse()
				return svg`<path fill=${color} fill-opacity="0.45" d="M${upper.join(' L')} L${lower.join(' L')} Z"></path>
					<path class="line" style="stroke-width:1.5" stroke=${color} stroke-dasharray=${this.dashed(row.service) ? '5 4' : 'none'} d="M${upper.join(' L')}"></path>`
			})
		})
	}

	/** A line, cut where there's no data; a value alone is a dot */
	private path (values: (number | null)[], x: number[], y: (v: number) => number) {
		let d = ''
		values.forEach((v, i) => {
			if (v === null) return
			const point = `${x[i].toFixed(1)},${y(v).toFixed(1)}`
			d += i && values[i - 1] !== null ? `L${point}` : `M${point}L${point}`
		})
		return d
	}

	private tooltip (total: boolean) {
		if (this.at === undefined) return nothing
		const { times, rows } = this.frame
		const unit = presetUnit(this.preset)
		const here = rows.map(row => ({ row, v: row.values[this.at!] })).filter((r): r is { row: Row, v: number } => r.v !== null).sort((a, b) => b.v - a.v)
		const x = this.x(times[this.at]) * 100
		return html`<div class="cross" style="left:${x}%"></div>
			<div class="tip" style=${x > 50 ? `right:calc(${100 - x}% + 10px)` : `left:calc(${x}% + 10px)`}>
				<div class="muted">${this.clock(times[this.at], true)}</div>
				${total && here.length > 1 ? html`<div><span class="key"></span><b>${formatValue(here.reduce((a, r) => a + r.v, 0), unit)}</b><span class="name">${t(this.lang, 'total')}</span></div>` : nothing}
				${here.slice(0, IN_TOOLTIP).map(({ row, v }) => html`<div><span class="key" style="background:${this.colorOf(row.service)}"></span><b>${formatValue(v, unit)}</b><span class="name">${this.name(row)}</span></div>`)}
				${here.length > IN_TOOLTIP ? html`<div class="muted">+ ${here.length - IN_TOOLTIP}</div>` : nothing}
				${here.length ? nothing : html`<div class="muted">${t(this.lang, 'noData')}</div>`}
			</div>`
	}

	private times () {
		return html`<div class="times">${[this.from, (this.from + this.to) / 2, this.to].map(v => html`<span>${this.clock(v)}</span>`)}</div>`
	}

	private bands () {
		const { times, rows } = this.frame
		const step = times.length > 1 ? times[1] - times[0] : this.to - this.from
		const at = (v: number) => Math.min(1, Math.max(0, this.x(v))) * 100
		return html`<div class="bands">${rows.map(row => html`<span>${this.name(row)}</span><div class="band">${runs(row).map(run => {
			const [a, b] = [at(times[run.from]), at(times[run.to - 1] + step)]
			const text = `${t(this.lang, run.up ? 'up' : 'down')}: ${this.clock(times[run.from])} – ${this.clock(Math.min(this.to, times[run.to - 1] + step))}`
			return html`<i class=${run.up ? '' : 'down'} title=${text} role="img" aria-label=${text} style="left:${a}%;width:${Math.max(0.4, b - a)}%;${run.up ? `background:${this.colorOf(row.service)}` : ''}"></i>`
		})}</div>`)}<span></span>${this.times()}</div>`
	}

	private table (form: string) {
		const unit = presetUnit(this.preset)
		const state = form === 'state'
		const share = (v: number | null) => v === null ? '—' : `${(v * 100).toFixed(v === 1 ? 0 : 1)} %`
		return html`<details><summary>${t(this.lang, 'table')}</summary><table>
			<thead><tr><th>${t(this.lang, 'service')}</th>${state ? html`<th>${t(this.lang, 'timeUp')}</th>` : html`<th>${t(this.lang, 'lastValue')}</th><th>${t(this.lang, 'average')}</th><th>${t(this.lang, 'maximum')}</th>`}</tr></thead>
			<tbody>${this.frame.rows.map(row => {
				const s = summary(row)
				return html`<tr><td><span class="key" style="background:${this.colorOf(row.service)}"></span>${this.name(row)}</td>
					${state ? html`<td>${share(s.average)}</td>` : [s.last, s.average, s.max].map(v => html`<td>${formatValue(v, unit)}</td>`)}</tr>`
			})}</tbody></table></details>`
	}

	override render () {
		const { times, rows } = this.frame
		if (!rows.length) return html`<div class="muted empty">${t(this.lang, 'noData')}</div>`
		const form = chartForm(this.preset)
		if (form === 'state') return html`${this.bands()}${this.table(form)}`
		const unit = presetUnit(this.preset)
		const tops = form === 'line' ? rows.flatMap(r => r.values.map(v => v ?? 0)) : times.map((_, i) => rows.reduce((a, r) => a + (r.values[i] ?? 0), 0))
		const top = niceTop(tops.reduce((a, b) => Math.max(a, b), 0), unit)
		return html`<div class="plot">
			<div class="ticks">${[top, top / 2, 0].map(v => html`<span>${formatValue(v, unit)}</span>`)}</div>
			<div class="area" tabindex="0" role="group" aria-label=${presetTitle(this.lang, this.preset)} @pointermove=${this.move} @pointerdown=${this.move}
				@pointerleave=${() => { this.at = undefined }} @blur=${() => { this.at = undefined }} @keydown=${this.key}>
				<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" aria-hidden="true">
					${[0, H / 2, H].map(y => svg`<line class="grid" x1="0" x2=${W} y1=${y} y2=${y}></line>`)}
					${this.marks(form, top)}
				</svg>
				${this.tooltip(form !== 'line')}
			</div>
			${this.times()}
		</div>${this.table(form)}`
	}
}

if (!customElements.get('ov-chart')) customElements.define('ov-chart', OvChart)

declare global {
	interface HTMLElementTagNameMap { 'ov-chart': OvChart }
}
