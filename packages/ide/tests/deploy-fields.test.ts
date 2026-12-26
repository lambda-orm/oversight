import assert from 'node:assert/strict'
import { test } from 'node:test'
import { at, missingIn, withValue } from '../src/deploy-fields.ts'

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
