import assert from 'node:assert/strict'
import { test } from 'node:test'
import { columnsOf, mapOf } from '../src/calls.ts'
import type { Call } from '../src/types.ts'

const call = (from: string | null, to: string): Call =>
	({ from: { name: from }, to: { name: to }, count: 1, errors: 0, totalMs: 1, maxMs: 1 })
const names = (calls: Call[]) => columnsOf(calls).map(c => c.map(p => p.name ?? '?'))

test('each one after the ones that call it; who isn\'t known, first', () => {
	assert.deepEqual(names([call('ide', 'gateway'), call('gateway', 'postgres'), call('gateway', 'mongo'), call(null, 'gateway')]),
		[['ide', '?'], ['gateway'], ['postgres', 'mongo']])
	// called directly too: after the last one that calls it
	assert.deepEqual(names([call('a', 'c'), call('a', 'b'), call('b', 'c')]), [['a'], ['b'], ['c']])
})

test('a loop has an end', () => {
	assert.deepEqual(names([call('a', 'b'), call('b', 'a')]), [['a'], ['b']])
	assert.deepEqual(names([call('x', 'a'), call('a', 'b'), call('b', 'a')]), [['x'], ['a'], ['b']])
})

test('the drawing has every call between its two ends', () => {
	const map = mapOf([call('a', 'b'), call('a', 'c'), call('c', 'a')])
	assert.equal(map.nodes.length, 3)
	assert.equal(map.edges.length, 3)
	for (const n of map.nodes) assert.ok(n.x >= 0 && n.y >= 0 && n.x < map.width && n.y < map.height)
	assert.deepEqual(mapOf([]).nodes, [])
})
