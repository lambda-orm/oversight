import assert from 'node:assert/strict'
import { test } from 'node:test'
import { begun, kindOf, servicesOf, withNamed, withService, withServices } from '../src/mapping.ts'
import { at, isRemote, missingIn, withRemote, withValue } from '../src/source-fields.ts'

test('a setting is read and written where it is, and what the form does not show stays', () => {
	const tool = { adapter: 'docker', events: true, compose: { project: 'shop', dir: '/srv' } }
	assert.equal(at(tool, 'compose.project'), 'shop')
	assert.equal(at(tool, 'endpoint'), '')
	assert.deepEqual(withValue(tool, 'compose.project', ' ${PROJECT:shop} '), { adapter: 'docker', events: true, compose: { project: '${PROJECT:shop}', dir: '/srv' } })
	assert.deepEqual(withValue({ adapter: 'docker', compose: { project: 'x' } }, 'compose.project', ''), { adapter: 'docker' })
	assert.equal(tool.compose.project, 'shop')
})

test('docker needs its project; kubernetes has a default for everything', () => {
	assert.ok(missingIn({ adapter: 'docker' }))
	assert.ok(!missingIn({ adapter: 'docker', compose: { project: '${P}' } }))
	assert.ok(!missingIn({ adapter: 'kubernetes' }))
})

test('a source of another machine needs who enters it, and how', () => {
	const host = { adapter: 'host' }
	assert.ok(!missingIn(host) && !isRemote(host))
	let remote = withRemote(host, true)
	assert.ok(isRemote(remote) && missingIn(remote))
	remote = withValue(withValue(remote, 'ssh.host', 'node1'), 'ssh.user', 'deploy')
	assert.ok(missingIn(remote))
	assert.ok(!missingIn(withValue(remote, 'ssh.password', '${PASSWORD}')))
	assert.deepEqual(withRemote(remote, false), host)
	assert.deepEqual(withValue(withValue(host, 'sudo', true), 'sudo', false), host)
	// kubernetes is reached by its kubeconfig
	assert.ok(!isRemote({ adapter: 'kubernetes', ssh: {} }))
})

test('the services of a source: found, by a mapping of the definition, or its own', () => {
	const source = { adapter: 'fake' }
	assert.equal(kindOf(source), 'found')
	assert.equal(kindOf(withNamed(source, 'cluster')), 'named')
	assert.deepEqual(withNamed(withNamed(source, 'cluster')), source)
	const own = withServices(withNamed(source, 'cluster'), begun(['web', 'db'], ['web', 'other']))
	assert.deepEqual(own, { adapter: 'fake', mapping: { services: { web: null } } })
	assert.deepEqual(servicesOf(withService(own, 'db', true, ' postgresql ')), { web: null, db: 'postgresql' })
	assert.deepEqual(servicesOf(withService(own, 'web', false)), {})
	assert.deepEqual(servicesOf({ adapter: 'fake', mapping: { services: ['a'] } }), { a: null })
})
