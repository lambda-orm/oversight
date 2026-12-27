import assert from 'node:assert/strict'
import { test } from 'node:test'
import { byLayer, countByState, matches, missingDependencies, seesOf, textOf } from '../src/text.ts'
import type { ServiceStatus, Status } from '../src/types.ts'

const svc = (id: string, state: ServiceStatus['workload']['state'], layer: string | null, deps: ServiceStatus['dependencies'] = []): ServiceStatus => ({
	id, name: id.split('/')[1], description: { en: `the ${id}`, es: `el ${id}` }, site: id.split('/')[0], layer, tags: ['t1'],
	supervised: true, optional: false, protected: false, stoppedOnPurpose: false, capabilities: [], unavailable: {},
	workload: { name: id, state, replicas: { current: 1, ready: 1 } }, dependencies: deps
})

test('textOf: the language asked, its base, English, the first; plain as it is', () => {
	assert.equal(textOf('plain', 'es'), 'plain')
	assert.equal(textOf({ en: 'a', es: 'b' }, 'es-AR'), 'b')
	assert.equal(textOf({ en: 'a', es: 'b' }, 'pt'), 'a')
	assert.equal(textOf({ fr: 'c' }, 'pt'), 'c')
	assert.equal(textOf(null), '')
})

test('counts, missing dependencies, layers in order with the unlayered last', () => {
	const services = [svc('a/x', 'running', 'data'), svc('a/y', 'blocked', null, [{ id: 'a/x', required: true, state: 'running' }, { id: 'b/z', required: true, state: 'unknown' }, { id: 'b/w', required: false, state: 'stopped' }]), svc('a/z', 'running', 'apps')]
	const status: Status = { site: 'a', stages: [], state: 'degraded', services, undeclared: [], platformErrors: {} }
	assert.deepEqual(countByState(status), { running: 2, blocked: 1 })
	assert.deepEqual(missingDependencies(services[1]), ['b/z'])
	assert.deepEqual(byLayer(services).map(([l, s]) => [l, s.map(x => x.id)]), [['data', ['a/x']], ['apps', ['a/z']], ['', ['a/y']]])
})

test('search: every word, "+" is AND, over id, description, layer, state and tags', () => {
	const s = svc('plant/broker', 'running', 'edge')
	assert.ok(matches(s, ''))
	assert.ok(matches(s, 'broker edge'))
	assert.ok(matches(s, 'plant+running'))
	assert.ok(matches(s, 'el plant', 'es'))
	assert.ok(!matches(s, 'broker+stopped'))
	assert.ok(matches({ ...s, protocols: ['mqtt'] }, 'mqtt t1'))
})

test('what a role sees of a service: everything, of an oversight that does not tell it', () => {
	assert.equal(seesOf({}, 'logs'), true)
	assert.equal(seesOf({ sees: ['metrics'] }, 'metrics'), true)
	assert.equal(seesOf({ sees: ['metrics'] }, 'logs'), false)
	assert.equal(seesOf({ sees: [] }, 'resources'), false)
})
