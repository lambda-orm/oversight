import assert from 'node:assert/strict'
import { test } from 'node:test'
import { bounds, formatBytes, formatValue, hostPresetUnit, pathOf, presetUnit, rankStats, seriesNames, totalOf } from '../src/format.ts'

test('bytes and values in their unit', () => {
	assert.equal(formatBytes(512), '512 B')
	assert.equal(formatBytes(1536), '1.50 KiB')
	assert.equal(formatBytes(200 * 1024 * 1024), '200 MiB')
	assert.equal(formatBytes(null), '—')
	assert.equal(formatValue(12.345, 'percent'), '12.3 %')
	assert.equal(formatValue(0.0421, 'seconds'), '42 ms')
	assert.equal(formatValue(3, 'perSecond'), '3.00/s')
	assert.deepEqual([0, 0.0042, 0.25, 12].map(v => formatValue(v, 'cores')), ['0.00', '0.004', '0.25', '12.0'])
	assert.equal(formatValue(Number.NaN, 'number'), '—')
})

test('a preset\'s unit from its name', () => {
	assert.equal(presetUnit('memory'), 'bytes')
	assert.equal(presetUnit('httpP95'), 'seconds')
	assert.equal(presetUnit('httpRate'), 'perSecond')
	assert.equal(presetUnit('httpErrors'), 'perSecond')
	assert.equal(presetUnit('cpu'), 'cores')
	assert.equal(presetUnit('up'), 'number')
})

test('a service\'s total and the ranking', () => {
	const total = totalOf([{ instance: 'a', cpuPercent: 10, memoryBytes: 100, memoryLimitBytes: 1000 }, { instance: 'b', cpuPercent: 5, memoryBytes: null, memoryLimitBytes: 1000 }])
	assert.equal(total.cpuPercent, 15)
	assert.equal(total.memoryBytes, 100)
	assert.equal(total.memoryLimitBytes, 2000)
	assert.equal(total.pids, null)
	const ranked = rankStats({ services: { 's/x': [{ instance: 'x', cpuPercent: 1, memoryBytes: 900 }], 's/y': [{ instance: 'y', cpuPercent: 9, memoryBytes: 10 }] }, errors: {} })
	assert.deepEqual(ranked.map(r => r[0]), ['s/y', 's/x'])
	assert.deepEqual(rankStats({ services: { 's/x': [{ instance: 'x', memoryBytes: 900 }], 's/y': [{ instance: 'y', memoryBytes: 10 }] }, errors: {} }, 'memoryBytes').map(r => r[0]), ['s/x', 's/y'])
})

test('bounds, paths and series names', () => {
	assert.equal(bounds([]), undefined)
	const b = bounds([{ labels: {}, points: [[0, 2], [10, 4]] }])
	assert.deepEqual(b, { t0: 0, t1: 10, min: 0, max: 4 })
	assert.equal(pathOf([[0, 2], [10, 4]], b!, 100, 40), 'M0.0,20.0 L100.0,0.0')
	// a flat zero series still has a span
	assert.deepEqual(bounds([{ labels: {}, points: [[5, 0]] }]), { t0: 5, t1: 6, min: 0, max: 1 })
	assert.deepEqual(seriesNames([{ labels: { a: '1', route: '/x' }, points: [] }, { labels: { a: '1', route: '/y' }, points: [] }], 'p'), ['/x', '/y'])
	assert.deepEqual(seriesNames([{ labels: { a: '1' }, points: [] }], 'p'), ['p'])
})

test('host presets: utilizations as ratios, I/O per second', () => {
	assert.equal(hostPresetUnit('cpu'), 'ratio')
	assert.equal(hostPresetUnit('memoryUsed'), 'ratio')
	assert.equal(hostPresetUnit('filesystem'), 'ratio')
	assert.equal(hostPresetUnit('memory'), 'bytes')
	assert.equal(hostPresetUnit('swap'), 'bytes')
	assert.equal(hostPresetUnit('diskIo'), 'bytesPerSecond')
	assert.equal(hostPresetUnit('network'), 'bytesPerSecond')
	assert.equal(hostPresetUnit('load'), 'number')
	assert.equal(formatValue(0.4893, 'ratio'), '48.9 %')
	assert.equal(formatValue(1536, 'bytesPerSecond'), '1.50 KiB/s')
})
