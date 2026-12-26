import assert from 'node:assert/strict'
import { test } from 'node:test'
import { close, open, restored } from '../src/tabs.ts'
import { type Data, keyOf, rowOf, treeOf, visible } from '../src/tree.ts'

const service = (name: string, state: string) => ({ id: `lab/${name}`, name, workload: { state } })
const data = {
	status: { services: [service('api', 'running'), service('db', 'stopped'), service('alone', 'running')] },
	topology: { layers: [{ id: 'data', name: 'Data', order: 2 }, { id: 'apps', name: { en: 'Apps', es: 'Aplicaciones' }, order: 1 }, { id: 'none', name: 'Empty', order: 3 }],
		nodes: [{ id: 'lab/api', layer: 'apps' }, { id: 'lab/db', layer: 'data' }, { id: 'lab/alone', layer: null }] },
	views: [{ name: 'default', title: { en: 'All', es: 'Todo' }, default: true }],
	definition: { site: 'lab', platforms: [{ name: 'here', adapter: 'docker' }, { name: 'cluster', adapter: 'kubernetes' }],
		sources: [{ name: 'loki', adapter: 'loki', kind: 'observability', signals: ['logs'], defaults: [], active: false }, { name: 'vm', adapter: 'victoriametrics', kind: 'observability', signals: ['metrics'], defaults: ['metrics'], active: true }, { name: 'here', adapter: 'docker', kind: 'deployment', signals: [], defaults: [], active: true }],
		stages: [{ name: 'default', title: 'default', active: true, sources: ['vm'] }],
		networks: [{ name: 'back', title: 'back', network: 'x_back', services: ['lab/db'] }], volumes: [{ name: 'data', title: 'data', services: [] }] },
	hosts: { hosts: [{ platform: 'here', host: { name: 'pc', state: 'ready' } }, { platform: 'cluster', host: { name: 'n1', state: 'notReady' } }], platformErrors: {} }
} as unknown as Data

test('the tree: services by layer, views, sources, stages, and hosts apart from nodes', () => {
	const rows = treeOf('c', data, 'es')
	assert.deepEqual(rows.map(r => r.label), ['Servicios', 'Vistas', 'Sources', 'Stages', 'Redes', 'Volúmenes', 'Hosts', 'Nodos'])
	assert.equal(rows[0].note, '2/3')
	assert.deepEqual(rows[0].children!.map(r => [r.label, r.children?.map(x => x.label)]), [['Aplicaciones', ['api']], ['Data', ['db']], ['alone', []]])
	assert.deepEqual(rows[2].children!.map(g => [g.label, g.children!.map(r => [r.label, r.faint])]), [['Despliegue', [['here', false]]], ['Observabilidad', [['vm', false], ['loki', true]]]])
	assert.deepEqual([rows[6], rows[7]].map(r => r.children!.map(x => [x.target!.id, x.state])), [[['here/pc', 'running']], [['cluster/n1', 'blocked']]])
	assert.equal(rowOf(rows, { conn: 'c', kind: 'service', id: 'lab/db' })?.state, 'stopped')
})

test('an oversight that tells only its services has only them', () => {
	const rows = treeOf('c', { status: data.status }, 'en')
	assert.deepEqual(rows.map(r => r.label), ['Services'])
	assert.equal(rows[0].children!.length, 3)
})

test('what is folded is not seen, and what the person did wins', () => {
	const rows = treeOf('c', data, 'en')
	const seen = (folded: Record<string, boolean>) => visible(rows, folded).map(x => x.row.label)
	assert.ok(seen({}).includes('api') && !seen({}).includes('vm'))
	assert.ok(!seen({ 'c|services': true }).includes('api'))
	assert.ok(seen({ 'c|sources': false }).includes('vm'))
})

test('tabs: opened once, the next one shown when the active goes, restored only of what there is', () => {
	const of = (id: string, conn = 'c') => ({ conn, kind: 'service' as const, id })
	let tabs = open(open(open({ list: [] }, of('a')), of('b')), of('d', 'other'))
	tabs = open(tabs, of('b'))
	assert.equal(tabs.list.length, 3)
	assert.equal(tabs.active, keyOf(of('b')))
	assert.equal(close(tabs, x => x.id === 'b').active, keyOf(of('d', 'other')))
	assert.equal(close(tabs, x => x.id !== 'a').active, keyOf(of('a')))
	assert.equal(close(tabs, () => true).active, undefined)
	assert.deepEqual(restored(tabs, ['c']).list.map(x => x.id), ['a', 'b'])
	assert.deepEqual(restored(null, ['c']), { list: [], active: undefined })
	assert.deepEqual(restored({ list: [{ conn: 'c', kind: 'nope' }] }, ['c']).list, [])
})
