import assert from 'node:assert/strict'
import { test } from 'node:test'
import { formatDuration, spanTree } from '../src/traces.ts'
import type { Span } from '../src/types.ts'

const span = (spanId: string, parentId: string | null, startMs: number): Span =>
	({ spanId, parentId, service: 's', name: spanId, kind: 'internal', startMs, durationMs: 1, error: false, attributes: {} })

test('spans as a tree: each after its parent, by start; orphans and loops are roots', () => {
	const rows = spanTree([span('c2', 'a', 5), span('a', null, 0), span('c1', 'a', 2), span('g', 'c1', 3), span('o', 'gone', 1), span('x', 'x', 9)])
	assert.deepEqual(rows.map(r => `${r.span.spanId}:${r.depth}`), ['a:0', 'c1:1', 'g:2', 'c2:1', 'o:0', 'x:0'])
})

test('durations as text', () => {
	assert.equal(formatDuration(0.4), '400 µs')
	assert.equal(formatDuration(3.456), '3.46 ms')
	assert.equal(formatDuration(42.31), '42.3 ms')
	assert.equal(formatDuration(1250), '1.25 s')
})
