import assert from 'node:assert/strict'
import { test } from 'node:test'
import { close, open, PREFERENCES, restored } from '../src/tabs.ts'
import { type Data, define, defined, type Kind, keyOf, type Row, rowOf, treeOf, visible } from '../src/tree.ts'

const service = (name: string, state: string, more = {}) => ({ id: `lab/${name}`, name, workload: { state }, ...more })
const data = {
	status: { services: [service('db', 'stopped', { criticality: 'N1', description: { en: 'Orders', es: 'Órdenes' } }), service('api', 'running', { tags: ['rest'], ports: [{ port: 80, name: 'http', protocol: 'http' }] }), service('alone', 'running')] },
	topology: { layers: [{ id: 'data', name: 'Data', order: 2 }, { id: 'apps', name: { en: 'Apps', es: 'Aplicaciones' }, order: 1 }, { id: 'none', name: 'Empty', order: 3 }],
		nodes: [{ id: 'lab/api', layer: 'apps' }, { id: 'lab/db', layer: 'data' }, { id: 'lab/alone', layer: null }] },
	views: [{ name: 'default', title: { en: 'All', es: 'Todo' }, default: true }],
	definition: { site: 'lab', sources: [{ name: 'here', title: 'here', adapter: 'docker', services: null }, { name: 'later', title: 'later', adapter: null, services: null }],
		observability: [{ signal: 'logs', name: 'loki', adapter: 'loki' }, { signal: 'metrics', name: 'vm', adapter: 'victoriametrics' }],
		networks: [{ name: 'back', title: 'back', network: 'x_back', services: ['lab/db'] }], volumes: [{ name: 'data', title: 'data', services: [] }] },
	hosts: { hosts: [{ platform: 'here', host: { name: 'pc', state: 'ready' } }], platformErrors: {} }
} as unknown as Data

const tree = (rows: Row[]): unknown[] => rows.map(r => r.children?.length ? [r.label, tree(r.children)] : r.label)

test('the tree: the domain with its services in one list, the application, and the infrastructure by its sides', () => {
	const rows = treeOf('c', data, 'es')
	assert.deepEqual(tree(rows), [
		['Dominio', [['Servicios', ['alone', 'api', 'db']], ['Volúmenes', ['data']]]],
		'Aplicación',
		['Infraestructura', [['Entrada', [['Vistas', ['Todo']]]], ['Salida', [['Sources', ['here', 'later']], ['Observabilidad', ['Logs', 'Métricas']], ['Redes', ['back']], ['Hosts', ['pc']]]]]]])
	assert.equal(rows[0].children![0].note, '2/3')
	const of = (kind: Kind, id?: string) => rowOf(rows, { conn: 'c', kind, id })
	assert.deepEqual([of('service', 'lab/db')?.state, of('service', 'lab/db')?.note], ['stopped', undefined])
	// how it is opened is in its tab
	assert.equal(of('service', 'lab/api')?.children, undefined)
	assert.equal(of('source', 'here')?.note, 'docker')
	assert.equal(of('signal', 'logs/loki')?.note, 'loki')
	assert.equal(of('host', 'here/pc')?.state, 'running')
})

test('the machines of kubernetes are nodes', () => {
	const definition = { ...data.definition!, sources: [{ name: 'here', title: 'here', adapter: 'kubernetes', services: null }] }
	assert.equal(treeOf('c', { ...data, definition }, 'en')[2].children!.at(-1)!.children!.at(-1)!.label, 'Nodes')
})

test('the services are found by any of their words, and the search stays when none is', () => {
	const services = (search: string) => treeOf('c', data, 'es', search)[0].children![0]
	const names = (search: string) => services(search).children!.map(r => r.label)
	assert.deepEqual(names(' '), ['alone', 'api', 'db'])
	assert.deepEqual([names('REST'), names('ordenes n1'), names('n1 rest')], [['api'], ['db'], []])
	assert.equal(services('nope').note, '2/3')
	assert.equal(visible([services('nope')], {})[0].open, true)
})

test('an oversight that tells only its services has only them', () => {
	assert.deepEqual(tree(treeOf('c', { status: data.status }, 'en')), [['Domain', [['Services', ['alone', 'api', 'db']]]]])
})

test('what is folded is not seen, and what the person did wins', () => {
	const rows = treeOf('c', data, 'en')
	const seen = (folded: Record<string, boolean>) => visible(rows, folded).map(x => x.row.label)
	assert.ok(seen({}).includes('api') && !seen({}).includes('back'))
	assert.ok(!seen({ 'c|services': true }).includes('api'))
	assert.ok(seen({ 'c|networks': false }).includes('back'))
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

test('a service of another stage is not counted, and it is not a failure', () => {
	const services = [service('api', 'running', { inStage: true }), service('gone', 'unknown', { inStage: false })]
	const all = treeOf('c', { status: { services } } as unknown as Data, 'en')[0].children![0]
	assert.equal(all.note, '1/1')
	assert.deepEqual([all.children![1].state, all.children![1].faint], [undefined, true])
})

test('who may change the definition sees all of it, with what adds and changes each thing', () => {
	const things = { files: [], sections: { services: [{ name: 'db', files: ['a'] }], stages: [{ name: 'production', files: ['a'] }], observability: [{ name: 'one/logs', files: ['a'] }, { name: 'two/logs', files: ['a'] }] } }
	const rows = treeOf('c', { ...data, things }, 'en')
	const all = visible(rows, new Proxy({}, { get: () => false }) as Record<string, boolean>).map(x => x.row)
	const adds = all.flatMap(r => r.add ? [defined(r.add).section] : [])
	assert.deepEqual(adds, ['services', 'volumes', 'nodes', 'layers', 'sites', 'views', 'sources', 'stages', 'observability', 'networks', 'volumeMappings', 'mappings'])
	assert.deepEqual(all.find(r => r.label === 'db')!.edit, define('c', 'services', 'db'))
	assert.equal(all.find(r => r.label === 'api')!.edit, undefined)
	assert.deepEqual(defined(rowOf(rows, define('c', 'observability', 'two/logs'))!.target!), { section: 'observability', name: 'two/logs' })
	assert.deepEqual(['order', 'defaults', 'placement', 'vars'].map(s => !!rowOf(rows, define('c', s as 'order', s))), [true, true, true, true])
	assert.ok(!visible(treeOf('c', data, 'en'), {}).some(x => x.row.add || x.row.edit))
})

test('the preferences are a tab of the application: once, and restored without any connection', () => {
	const tabs = open(open({ list: [] }, PREFERENCES), { ...PREFERENCES })
	assert.equal(tabs.list.length, 1)
	assert.deepEqual(restored(JSON.parse(JSON.stringify(tabs)), []), { list: [PREFERENCES], active: keyOf(PREFERENCES) })
	assert.deepEqual(restored({ list: [{ conn: '', kind: 'services' }] }, []).list, [])
})

test('a view has its roles under it, and each one opens it as that role', () => {
	const views = [{ name: 'shop', title: 'Shop', default: true, roles: [{ name: 'support', title: { en: 'Support', es: 'Soporte' } }] }, { name: 'all', title: 'All', default: false }]
	const rows = treeOf('c', { ...data, views } as Data, 'es')
	assert.deepEqual(tree(rows[2].children![0].children!), [['Vistas', [['Shop', ['Soporte']], 'All']]])
	assert.equal(rowOf(rows, { conn: 'c', kind: 'view', id: 'shop/support' })?.icon, 'role')
	assert.equal(rowOf(rows, { conn: 'c', kind: 'view', id: 'shop' })?.label, 'Shop')
})
