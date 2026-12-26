import assert from 'node:assert/strict'
import { test } from 'node:test'
import { alertsOf, elapsed } from '../src/alerts.ts'
import type { Alert } from '../src/types.ts'

const alert = (name: string, serviceId?: string): Alert =>
	({ id: name, name, level: 'warning', silenced: false, since: '2026-12-26T10:00:00Z', source: 's', serviceId, labels: {} })

test('the alerts of a view, and the ones of no service', () => {
	const all = [alert('a', 'main/orders'), alert('b', 'main/web'), alert('c')]
	const names = (list: Alert[]) => list.map(a => a.name)
	const some = alertsOf(all, new Set(['main/web']))
	assert.deepEqual([names(some.own), names(some.loose)], [['b'], ['c']])
	assert.deepEqual(names(alertsOf(all).own), ['a', 'b'])
})

test('since when', () => {
	const at = (secs: number) => elapsed('2026-12-26T10:00:00Z', Date.parse('2026-12-26T10:00:00Z') + secs * 1000)
	assert.deepEqual([at(-5), at(40), at(720), at(3600), at(3720), at(86400), at(273600)], ['0 s', '40 s', '12 min', '1 h', '1 h 2 min', '1 d', '3 d 4 h'])
	assert.equal(elapsed(''), '')
})
