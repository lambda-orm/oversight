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
