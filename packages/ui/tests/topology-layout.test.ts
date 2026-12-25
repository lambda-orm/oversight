import assert from 'node:assert/strict'
import { test } from 'node:test'
import { arrange, lanesOf } from '../src/topology-layout.ts'
import type { Topology } from '../src/types.ts'

const topology: Topology = {
	site: 's',
	layers: [{ id: 'data', name: 'Data', order: 2 }, { id: 'apps', name: 'Apps', order: 1 }],
	nodes: [
		{ id: 's/db', kind: 'service', name: 'db', site: 's', layer: 'data', supervised: true },
		{ id: 's/cache', kind: 'service', name: 'cache', site: 's', layer: 'data', supervised: true },
		{ id: 's/api', kind: 'service', name: 'api', site: 's', layer: 'apps', supervised: true },
		{ id: 's/web', kind: 'service', name: 'web', site: 's', layer: 'apps', supervised: true },
		{ id: 's/x', kind: 'external', name: 'x', site: 's', supervised: false }
	],
	relations: [{ from: 's/web', to: 's/cache', kind: 'calls', required: true }, { from: 's/api', to: 's/db', kind: 'calls', required: true }]
}

test('lanes by the layers\' order, the layout\'s first, no layer last, hidden left out', () => {
	assert.deepEqual(lanesOf(topology).map(([l]) => l), ['apps', 'data', ''])
	assert.deepEqual(lanesOf(topology, { layers: ['data'], hidden: ['s/x'] }).map(([l]) => l), ['data', 'apps'])
})

test('right: a column per layer, ordered so links don\'t cross; a saved place wins', () => {
	const { positions, lanes } = arrange(topology)
	assert.ok(positions['s/api'][0] < positions['s/db'][0])
	assert.equal(positions['s/api'][0], positions['s/web'][0])
	// api above web, so db above cache (their links don't cross)
	assert.equal(positions['s/api'][1] < positions['s/web'][1], positions['s/db'][1] < positions['s/cache'][1])
	const lane = lanes.find(l => l.id === 'apps')!
	assert.ok(lane.x <= positions['s/api'][0] && lane.y < positions['s/api'][1])
	const saved = arrange(topology, { nodes: { 's/db': [900, 40] } })
	assert.deepEqual(saved.positions['s/db'], [900, 40])
})

test('down: a row per layer', () => {
	const { positions } = arrange(topology, { direction: 'down' })
	assert.ok(positions['s/api'][1] < positions['s/db'][1])
	assert.equal(positions['s/api'][1], positions['s/web'][1])
})

test('a grid: each lane in its cell, its nodes with it; one moved by hand stays inside', () => {
	const grid = { apps: { x: 0, y: 0, w: 6, direction: 'vertical' as const }, data: { x: 0, y: 3, w: 12, direction: 'horizontal' as const } }
	const { positions, lanes, grid: used } = arrange(topology, { grid })
	assert.equal(positions['s/api'][0], positions['s/web'][0])
	assert.equal(positions['s/db'][1], positions['s/cache'][1])
	assert.ok(positions['s/db'][1] > positions['s/api'][1])
	// x has no layer and no cell: at the bottom
	assert.deepEqual(Object.keys(used!), ['apps', 'data', ''])
	assert.equal(used![''].y, 5)
	const at = (y: number) => arrange(topology, { grid: { ...grid, data: { ...grid.data, y } }, nodes: { 's/db': [30, 9999] } })
	const lane = lanes.find(l => l.id === 'data')!
	assert.equal(at(3).positions['s/db'][0], lane.x + 30)
	assert.ok(at(3).positions['s/db'][1] < lane.y + lane.height)
})

test('a layout without a grid keeps its places', () => {
	const { positions, grid } = arrange(topology, { nodes: { 's/db': [900, 40], 's/api': [-50, 7] } })
	assert.deepEqual([positions['s/db'], positions['s/api'], grid], [[900, 40], [-50, 7], undefined])
})

test('a link over others of its line goes round them; to the next one, straight', () => {
	const line = { ...topology, nodes: ['a', 'b', 'c', 'd'].map(id => ({ id, kind: 'service', name: id, site: 's', layer: 'apps', supervised: true })),
		relations: [['a', 'b'], ['a', 'c'], ['a', 'd']].map(([from, to]) => ({ from, to, kind: 'calls' as const, required: true })) }
	for (const direction of ['horizontal', 'vertical'] as const) {
		const { routes, positions, lanes: [lane] } = arrange(line, { grid: { apps: { x: 0, y: 0, w: 12, direction } } })
		assert.deepEqual(Object.keys(routes).sort(), ['a>c', 'a>d'])
		const across = direction === 'horizontal' ? 1 : 0
		const at = ['a>c', 'a>d'].map(k => routes[k][0][across])
		assert.ok(at.every(v => v < positions.a[across] && v > (across ? lane.y : lane.x)) && at[0] !== at[1])
	}
})
