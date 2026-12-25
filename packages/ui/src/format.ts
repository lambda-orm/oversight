// Pure helpers for resources and charts (no DOM): units, the unit of a preset, a series as an SVG path. Tested with
// node --test.
import type { AllStats, InstanceStats, Series } from './types.ts'

export type Unit = 'bytes' | 'bytesPerSecond' | 'percent' | 'ratio' | 'cores' | 'seconds' | 'perSecond' | 'number'

const BYTES = ['B', 'KiB', 'MiB', 'GiB', 'TiB']

/** 1536 → "1.5 KiB" */
export const formatBytes = (n: number | null | undefined): string => {
	if (n == null || !Number.isFinite(n)) return '—'
	let v = Math.abs(n)
	let i = 0
	while (v >= 1024 && i < BYTES.length - 1) { v /= 1024; i++ }
	const digits = v >= 100 || i === 0 ? 0 : v >= 10 ? 1 : 2
	return `${n < 0 ? '-' : ''}${v.toFixed(digits)} ${BYTES[i]}`
}

/** A value in its unit, short */
export const formatValue = (v: number | null | undefined, unit: Unit): string => {
	if (v == null || !Number.isFinite(v)) return '—'
	const short = (x: number) => Math.abs(x) >= 100 ? x.toFixed(0) : Math.abs(x) >= 10 ? x.toFixed(1) : x.toFixed(2)
	switch (unit) {
		case 'bytes': return formatBytes(v)
		case 'bytesPerSecond': return `${formatBytes(v)}/s`
		case 'percent': return `${short(v)} %`
		case 'ratio': return `${short(v * 100)} %`
		case 'cores': return v !== 0 && Math.abs(v) < 0.1 ? v.toFixed(3) : short(v)
		case 'seconds': return v < 1 ? `${(v * 1000).toFixed(v < 0.01 ? 1 : 0)} ms` : `${short(v)} s`
		case 'perSecond': return `${short(v)}/s`
		default: return short(v)
	}
}

/** The unit of a metrics preset, from its name (memory → bytes, …P95 → seconds, …Rate/Errors → per second) */
export const presetUnit = (preset: string): Unit => {
	const p = preset.toLowerCase()
	if (/network|diskio|io$/.test(p)) return 'bytesPerSecond'
	if (/memory|bytes|rss|heap/.test(p)) return 'bytes'
	if (/p\d\d|latency|duration|seconds/.test(p)) return 'seconds'
	if (/rate|errors|requests|throughput/.test(p)) return 'perSecond'
	if (/cpu/.test(p)) return 'cores'
	if (/percent|ratio|usage/.test(p)) return 'percent'
	return 'number'
}

/** The unit of a host preset (OpenTelemetry's system.* metrics: utilizations are ratios, I/O is bytes per second) */
export const hostPresetUnit = (preset: string): Unit => {
	const p = preset.toLowerCase()
	if (/io$|network|throughput/.test(p)) return 'bytesPerSecond'
	if (p === 'cpu' || /used|utilization|filesystem/.test(p)) return 'ratio'
	if (/memory|swap|bytes/.test(p)) return 'bytes'
	if (/load/.test(p)) return 'number'
	return presetUnit(preset)
}

/** The sum of a service's instances (a service may run several) */
export const totalOf = (instances: InstanceStats[]): InstanceStats => {
	const sum = (k: keyof InstanceStats) => {
		const values = instances.map(i => i[k]).filter((v): v is number => typeof v === 'number')
		return values.length ? values.reduce((a, b) => a + b, 0) : null
	}
	return {
		instance: instances.map(i => i.instance).join(', '),
		cpuPercent: sum('cpuPercent'),
		memoryBytes: sum('memoryBytes'),
		memoryLimitBytes: instances.length === 1 ? instances[0].memoryLimitBytes ?? null : sum('memoryLimitBytes'),
		networkRxBytes: sum('networkRxBytes'),
		networkTxBytes: sum('networkTxBytes'),
		blockReadBytes: sum('blockReadBytes'),
		blockWriteBytes: sum('blockWriteBytes'),
		pids: sum('pids')
	}
}

/** Every service's total, the heaviest first by the key asked */
export const rankStats = (all: AllStats, by: 'cpuPercent' | 'memoryBytes' = 'cpuPercent'): [string, InstanceStats][] =>
	Object.entries(all.services).map(([id, inst]) => [id, totalOf(inst)] as [string, InstanceStats])
		.sort((a, b) => (b[1][by] ?? -1) - (a[1][by] ?? -1) || a[0].localeCompare(b[0]))

export interface Bounds { t0: number, t1: number, min: number, max: number }

/** The time and value bounds of some series (the value's from 0 unless negative; never a zero span) */
export const bounds = (series: Series[]): Bounds | undefined => {
	const points = series.flatMap(s => s.points)
	if (!points.length) return undefined
	let t0 = Infinity, t1 = -Infinity, min = 0, max = -Infinity
	for (const [t, v] of points) {
		t0 = Math.min(t0, t); t1 = Math.max(t1, t)
		min = Math.min(min, v); max = Math.max(max, v)
	}
	if (max <= min) max = min + 1
	if (t1 <= t0) t1 = t0 + 1
	return { t0, t1, min, max }
}

/** A series as the `d` of an SVG path inside width × height (y grows down) */
export const pathOf = (points: [number, number][], b: Bounds, width: number, height: number): string =>
	points.map(([t, v], i) => {
		const x = ((t - b.t0) / (b.t1 - b.t0)) * width
		const y = height - ((v - b.min) / (b.max - b.min)) * height
		return `${i ? 'L' : 'M'}${x.toFixed(1)},${y.toFixed(1)}`
	}).join(' ')

/** A series' name from the labels that differ between the series (none: the preset's) */
export const seriesNames = (series: Series[], fallback: string): string[] => {
	const keys = new Set(series.flatMap(s => Object.keys(s.labels)))
	const varying = [...keys].filter(k => new Set(series.map(s => s.labels[k])).size > 1)
	return series.map(s => varying.length ? varying.map(k => s.labels[k] ?? '').join(' ') : fallback)
}

/** HH:MM of a unix time, local */
export const clock = (unix: number): string => {
	const d = new Date(unix * 1000)
	return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}
