import assert from 'node:assert/strict'
import { test } from 'node:test'
import { align, byService, chartForm, condense, isDashed, niceTop, runs, serviceColor, SERVICE_PALETTE, stack, summary } from '../src/history.ts'

const series = (service: string, points: [number, number][], labels = {}) => ({ labels: { service, ...labels }, points })

test('each metric in the form that suits it', () => {
	const forms = Object.fromEntries(['containerCpu', 'containerMemory', 'containerNetwork', 'containerDiskIo', 'httpRate', 'httpErrors', 'httpP95', 'cpu', 'memory', 'up', 'other'].map(p => [p, chartForm(p)]))
	assert.deepEqual(forms, { containerCpu: 'area', containerMemory: 'area', containerNetwork: 'line', containerDiskIo: 'line', httpRate: 'columns', httpErrors: 'columns', httpP95: 'line', cpu: 'area', memory: 'area', up: 'state', other: 'line' })
})

test('a colour per service, dashed from the 13th', () => {
	assert.equal(new Set(SERVICE_PALETTE).size, 12)
	assert.equal(new Set(SERVICE_PALETTE.map((_, i) => serviceColor(i))).size, 12)
	assert.equal(serviceColor(12), serviceColor(0))
	assert.deepEqual([0, 11, 12, 23, 24].map(isDashed), [false, false, true, true, false])
})

test('series a few ms apart fall on the same times, and a hole stays a hole', () => {
	const frame = align([series('a', [[100, 1], [110, 2], [120, 3]]), series('b', [[100.4, 5], [120.4, 7]]), series('c', [])])
	assert.deepEqual(frame.times, [100, 110, 120])
	assert.deepEqual(frame.rows.map(r => r.values), [[1, 2, 3], [5, null, 7]])
	assert.deepEqual(align([]), { times: [], rows: [] })
	assert.deepEqual(align([series('a', [[5, 1]])]).times, [5])
})

test('several series of a service: told apart by their labels, or joined', () => {
	const frame = align([series('a', [[0, 1], [1, 2]], { route: '/x', job: 'j' }), series('a', [[0, 10]], { route: '/y', job: 'j' }), series('b', [[0, 4]])])
	assert.deepEqual(frame.rows.map(r => r.detail), ['/x', '/y', ''])
	assert.deepEqual(byService(frame).rows.map(r => r.values), [[11, 2], [4, null]])
	assert.deepEqual(byService(frame, 'max').rows[0].values, [10, 2])
	assert.deepEqual(frame.rows[0].values, [1, 2])
})

test('stacks and columns', () => {
	const { rows } = align([series('a', [[0, 1], [1, 2]]), series('b', [[0, 3]])])
	assert.deepEqual(stack(rows), [[[0, 1], [0, 2]], [[1, 4], [2, 2]]])
	const small = condense({ times: [0, 1, 2, 3, 4], rows: [{ service: 'a', detail: '', values: [1, 3, null, 5, null] }] }, 3)
	assert.deepEqual(small.times, [0.5, 2.5, 4])
	assert.deepEqual(small.rows[0].values, [2, 5, null])
})

test('round scales, in powers of 1024 for bytes', () => {
	assert.equal(niceTop(0, 'number'), 1)
	assert.equal(niceTop(7.2, 'number'), 8)
	assert.equal(niceTop(0.021, 'cores'), 0.03)
	assert.equal(niceTop(100, 'number'), 100)
	assert.equal(niceTop(1.5 * 1024 ** 3, 'bytes'), 1.6 * 1024 ** 3)
	assert.ok(niceTop(1010 * 1024, 'bytes') >= 1010 * 1024)
})

test('what a table and a band say', () => {
	const row = { service: 'a', detail: '', values: [1, 1, null, 0, 1] }
	assert.deepEqual(summary(row), { last: 1, average: 0.75, max: 1 })
	assert.deepEqual(summary({ ...row, values: [null] }), { last: null, average: null, max: null })
	assert.deepEqual(runs(row), [{ from: 0, to: 2, up: true }, { from: 3, to: 4, up: false }, { from: 4, to: 5, up: true }])
})
