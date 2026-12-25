// The arithmetic of <ov-history> and its charts (no DOM): which chart suits each metric, each service's colour, the series
// of several services on the same times, stacks and scales. Tested with node --test.
import { presetUnit, type Unit } from './format.ts'
import type { Series } from './types.ts'

/** How a metric is drawn: `area`, stacked (what adds up to a total: CPU, memory); `columns`, stacked (how many there
 * were: requests, errors); `line` (each one by itself: latency, I/O); `state`, a band per service (up or down) */
export type ChartForm = 'area' | 'columns' | 'line' | 'state'

export const chartForm = (preset: string): ChartForm => {
	if (/^(up|alive|healthy|ready)$/i.test(preset)) return 'state'
	switch (presetUnit(preset)) {
		case 'cores': case 'bytes': return 'area'
		case 'perSecond': return 'columns'
		default: return 'line'
	}
}

/** Twelve colours that differ from their neighbours with any colour vision, with contrast 3:1 on the light surface and on
 * the dark one. A theme changes them with --ov-service-1 … --ov-service-12. */
export const SERVICE_PALETTE = ['#1e7246', '#f853b4', '#87548c', '#2794fb', '#8f5f13', '#af77d0', '#9b980b', '#cf106f', '#2271a0', '#db6c67', '#504fe5', '#249c8a']

/** The colour of a service, by its place among all of them (not among the shown ones: hiding one repaints none) */
export const serviceColor = (index: number): string => {
	const i = Math.max(0, index) % SERVICE_PALETTE.length
	return `var(--ov-service-${i + 1}, ${SERVICE_PALETTE[i]})`
}

/** The second dozen repeats the colours, dashed */
export const isDashed = (index: number): boolean => Math.floor(index / SERVICE_PALETTE.length) % 2 === 1

export interface Row {
	service: string
	/** What tells apart the series of the same service (a route, a mount point); empty when it has one */
	detail: string
	/** One per time; null where it has none */
	values: (number | null)[]
}

/** Several series on the same times */
export interface Frame { times: number[], rows: Row[] }

/** The series on common times. Each service is asked for by itself, so its times may be some ms away from the others'. */
export const align = (series: Series[]): Frame => {
	const drawn = series.filter(s => s.points.length)
	if (!drawn.length) return { times: [], rows: [] }
	let step = Infinity
	let first = Infinity
	let last = -Infinity
	for (const { points } of drawn) {
		points.forEach(([t], i) => { if (i && t > points[i - 1][0]) step = Math.min(step, t - points[i - 1][0]) })
		first = Math.min(first, points[0][0])
		last = Math.max(last, points.at(-1)![0])
	}
	if (!Number.isFinite(step)) step = Math.max(1, last - first)
	const count = Math.round((last - first) / step) + 1
	const names = new Map<string, Series[]>()
	for (const s of drawn) names.set(s.labels.service ?? '', [...names.get(s.labels.service ?? '') ?? [], s])
	const rows = drawn.map(s => {
		const values: (number | null)[] = Array(count).fill(null)
		for (const [t, v] of s.points) if (Number.isFinite(v)) values[Math.round((t - first) / step)] = v
		const service = s.labels.service ?? ''
		const mine = names.get(service)!
		const varying = mine.length > 1 ? Object.keys(s.labels).filter(k => new Set(mine.map(m => m.labels[k])).size > 1) : []
		return { service, detail: varying.map(k => s.labels[k]).join(' '), values }
	})
	return { times: Array.from({ length: count }, (_, i) => first + i * step), rows }
}

/** One row per service: the sum of its series (or their maximum) */
export const byService = (frame: Frame, join: 'sum' | 'max' = 'sum'): Frame => {
	const rows = new Map<string, Row>()
	for (const row of frame.rows) {
		const has = rows.get(row.service)
		if (!has) { rows.set(row.service, { ...row, detail: '' }); continue }
		has.values = has.values.map((v, i) => {
			const w = row.values[i]
			return v === null ? w : w === null ? v : join === 'sum' ? v + w : Math.max(v, w)
		})
	}
	return { times: frame.times, rows: [...rows.values()] }
}

/** At most `most` times, each the average of the ones it covers: columns wide enough to be seen */
export const condense = (frame: Frame, most: number): Frame => {
	const size = Math.ceil(frame.times.length / most)
	if (size <= 1) return frame
	const groups = Array.from({ length: Math.ceil(frame.times.length / size) }, (_, g) => [g * size, Math.min(frame.times.length, (g + 1) * size)])
	return {
		times: groups.map(([a, b]) => (frame.times[a] + frame.times[b - 1]) / 2),
		rows: frame.rows.map(row => ({ ...row, values: groups.map(([a, b]) => {
			const had = row.values.slice(a, b).filter((v): v is number => v !== null)
			return had.length ? had.reduce((x, y) => x + y, 0) / had.length : null
		}) }))
	}
}

/** Where each row begins and ends at each time, one on top of the other */
export const stack = (rows: Row[]): [number, number][][] => {
	const top: number[] = []
	return rows.map(row => row.values.map((v, i) => {
		const from = top[i] ?? 0
		top[i] = from + (v ?? 0)
		return [from, top[i]]
	}))
}

/** The top of a scale: the first round number from the maximum up (in the powers of 1024 for bytes) */
export const niceTop = (max: number, unit: Unit): number => {
	if (!(max > 0)) return 1
	const bytes = unit === 'bytes' || unit === 'bytesPerSecond'
	const power = bytes ? 1024 ** Math.floor(Math.log(max) / Math.log(1024)) : 1
	const scaled = max / power
	const ten = 10 ** Math.floor(Math.log10(scaled))
	return ([1, 1.2, 1.6, 2, 3, 4, 5, 6, 8, 10].find(m => m * ten >= scaled * 0.999999) ?? 10) * ten * power
}

export interface Summary { last: number | null, average: number | null, max: number | null }

/** What the table of a chart says of a row */
export const summary = (row: Row): Summary => {
	const had = row.values.filter((v): v is number => v !== null)
	if (!had.length) return { last: null, average: null, max: null }
	return { last: had.at(-1)!, average: had.reduce((a, b) => a + b, 0) / had.length, max: had.reduce((a, b) => Math.max(a, b)) }
}

/** The runs of a row with the same state: [from, to) in times, and whether it was up; without data there is no run */
export const runs = (row: Row): { from: number, to: number, up: boolean }[] => {
	const out: { from: number, to: number, up: boolean }[] = []
	row.values.forEach((v, i) => {
		if (v === null) return
		const last = out.at(-1)
		if (last && last.to === i && last.up === v > 0) last.to = i + 1
		else out.push({ from: i, to: i + 1, up: v > 0 })
	})
	return out
}
