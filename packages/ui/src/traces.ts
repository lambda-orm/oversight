// A trace's pure helpers (no DOM): durations as text and the spans as a tree.
import type { Span } from './types.ts'

/** 0.4 ms, 12 ms, 1.25 s */
export const formatDuration = (ms: number): string => {
	if (!Number.isFinite(ms)) return '—'
	if (ms < 1) return `${(ms * 1000).toFixed(0)} µs`
	if (ms < 1000) return `${ms < 10 ? ms.toFixed(2) : ms < 100 ? ms.toFixed(1) : ms.toFixed(0)} ms`
	return `${(ms / 1000).toFixed(ms < 10000 ? 2 : 1)} s`
}

/** A trace's spans as a tree in order: each span after its parent, by start; with its depth */
export const spanTree = (spans: Span[]): { span: Span, depth: number }[] => {
	const ids = new Set(spans.map(s => s.spanId))
	const children = new Map<string, Span[]>()
	const roots: Span[] = []
	for (const s of spans) {
		if (s.parentId && ids.has(s.parentId) && s.parentId !== s.spanId) {
			const list = children.get(s.parentId) ?? []
			list.push(s)
			children.set(s.parentId, list)
		} else roots.push(s)
	}
	const out: { span: Span, depth: number }[] = []
	const seen = new Set<string>()
	const walk = (s: Span, depth: number) => {
		if (seen.has(s.spanId)) return
		seen.add(s.spanId)
		out.push({ span: s, depth })
		for (const c of (children.get(s.spanId) ?? []).sort((a, b) => a.startMs - b.startMs)) walk(c, depth + 1)
	}
	for (const r of roots.sort((a, b) => a.startMs - b.startMs)) walk(r, 0)
	return out
}
