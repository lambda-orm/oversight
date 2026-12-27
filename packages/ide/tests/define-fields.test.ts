import assert from 'node:assert/strict'
import { test } from 'node:test'
import { choose, chosen, closed, type Field, FIELDS, fromRows, goodName, local, opened, placed, put, renamed, rows, seen, sees, withLocal } from '../src/define-fields.ts'

const field = (section: keyof typeof FIELDS, path: string): Field => FIELDS[section]!.find(f => f.path === path)!

test('a value is put where it goes, and nothing of the rest changes', () => {
	const service = { group: 'back', attributes: { a: 1 }, license: { name: 'MIT' } }
	assert.deepEqual(put(service, 'license.url', 'https://x'), { ...service, license: { name: 'MIT', url: 'https://x' } })
	assert.deepEqual(put(service, 'license.name', ''), { group: 'back', attributes: { a: 1 } })
	assert.deepEqual(Object.keys(put(service, 'group', 'front')), ['group', 'attributes', 'license'])
	assert.deepEqual(put({ protected: true }, 'protected', false), {})
	assert.deepEqual(put({ a: 1 }, '', { b: '2' }), { b: '2' })
})

test('which services, in a line and back', () => {
	const list = ['web', 'order*', { tag: 'sales' }, { group: 'telemetry', site: 'home', exclude: true }, { name: 'x', exclude: true }]
	assert.equal(chosen(list), 'web, order*, tag=sales, !group=telemetry&site=home, !name=x')
	assert.deepEqual(choose(chosen(list)), list)
	assert.deepEqual(choose('web, !old,'), ['web', { name: 'old', exclude: true }])
	assert.equal(chosen(undefined), '')
})

test('the ports are a map by their number, and what a row has beyond its columns stays', () => {
	const ports = field('services', 'ports')
	const written = { 8080: { name: 'http', other: 1 }, 5432: {} }
	assert.deepEqual(rows(written, ports), [{ port: '5432' }, { port: '8080', name: 'http', other: 1 }])
	assert.deepEqual(fromRows(rows(written, ports), ports), written)
	// one that is being added isn't written until it has its number
	assert.deepEqual(fromRows([{ name: 'x' }], ports), {})
})

test('a volume may be only its name', () => {
	const volumes = field('services', 'volumes')
	assert.deepEqual(rows(['data', { name: 'logs', path: '/l' }], volumes), [{ name: 'data' }, { name: 'logs', path: '/l' }])
	assert.deepEqual(opened('volumeMappings', 'shop_data'), { source: 'shop_data' })
	assert.equal(closed('volumeMappings', { source: 'shop_data' }), 'shop_data')
	assert.deepEqual(closed('volumeMappings', { source: 'x', type: 'pvc' }), { source: 'x', type: 'pvc' })
})

test('the variables', () => {
	const vars = field('stages', 'vars')
	assert.deepEqual(rows({ region: 'eu', n: 1 }, vars), [{ key: 'region', value: 'eu' }, { key: 'n', value: '1' }])
	assert.deepEqual(fromRows([{ key: 'region', value: 'us' }, { value: 'x' }], vars), { region: 'us' })
})

test('a text by language changes in the one that is seen', () => {
	const title = { en: 'Sales', es: 'Ventas' }
	assert.deepEqual([local(title, 'es'), local('Sales', 'es'), local({ en: 'x' }, 'es')], ['Ventas', 'Sales', ''])
	assert.deepEqual(withLocal(title, 'es', 'Venta'), { en: 'Sales', es: 'Venta' })
	assert.deepEqual(withLocal(title, 'es', ''), { en: 'Sales' })
	assert.equal(withLocal('Sales', 'es', 'Ventas'), 'Ventas')
})

test('a known service that is called something else answers by that name', () => {
	const value = { endpoints: [{ name: 'http', url: 'http://grafana:3000/x' }, { name: 'other', url: 'http://else:1' }] }
	assert.deepEqual(renamed(value, 'grafana', 'panels').endpoints, [{ name: 'http', url: 'http://panels:3000/x' }, { name: 'other', url: 'http://else:1' }])
	assert.equal(renamed(value, 'grafana', ''), value)
})

test('the names', () => {
	assert.deepEqual([goodName('services', 'orders-db'), goodName('services', 'Orders'), goodName('views', 'Sales.1')], [true, false, true])
	assert.deepEqual(['logs', 'victoria/logs', 'other', 'a/b/logs'].map(n => goodName('observability', n)), [true, true, false, false])
})

test('what a role sees of some services is written in the same line', () => {
	const list = [{ group: 'back' }, { name: 'db', see: ['metrics', 'logs'] }, { name: 'mail', see: [] }]
	assert.equal(chosen(list), 'group=back, name=db&see=metrics+logs, name=mail&see=none')
	assert.deepEqual(choose(chosen(list)), list)
})

test('a role that sees only the state is not one that sees everything', () => {
	const column: Field = { path: 'see', label: 'sees', kind: 'sees' }
	assert.deepEqual([sees(undefined), sees([]), sees(['logs', 'metrics'])], ['', 'none', 'logs, metrics'])
	assert.deepEqual([seen(''), seen('none'), seen('logs, metrics')], [undefined, [], ['logs', 'metrics']])
	assert.deepEqual(placed({ name: 'a' }, column, seen('none')), { name: 'a', see: [] })
	assert.deepEqual(placed({ name: 'a', see: [] }, column, seen('')), { name: 'a' })
})
