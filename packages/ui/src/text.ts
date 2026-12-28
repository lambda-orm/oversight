// Pure helpers of the elements (no DOM): texts by language, the summary of a status. Tested with node --test.
import type { Aspect, ServiceStatus, State, Status, Text } from './types.ts'

/** A configuration text in the language asked for, else English, else the first one; plain text as it is */
export const textOf = (text: Text | null | undefined, lang = 'en'): string => {
	if (text == null) return ''
	if (typeof text === 'string') return text
	const base = lang.split('-')[0]
	return text[lang] ?? text[base] ?? text.en ?? Object.values(text)[0] ?? ''
}

/** How many services are in each state */
export const countByState = (status: Status): Partial<Record<State, number>> => {
	const counts: Partial<Record<State, number>> = {}
	// one that this stage doesn't have isn't in any state
	for (const s of status.services.filter(s => s.inStage !== false)) counts[s.workload.state] = (counts[s.workload.state] ?? 0) + 1
	return counts
}

/** The required dependencies that are not running: why a service can't work */
export const missingDependencies = (service: ServiceStatus): string[] =>
	service.dependencies.filter(d => d.required && d.state !== 'running').map(d => d.id)

/** Whether who asks sees that of the service: an oversight that doesn't tell it shows everything */
export const seesOf = (service: Pick<ServiceStatus, 'sees'>, aspect: Aspect): boolean => service.sees?.includes(aspect) ?? true

/** Services grouped by layer, in the order they come (the daemon's order), the ones without a layer last */
export const byLayer = (services: ServiceStatus[]): [string, ServiceStatus[]][] => {
	const groups = new Map<string, ServiceStatus[]>()
	for (const s of services) {
		const key = s.layer ?? ''
		if (!groups.has(key)) groups.set(key, [])
		groups.get(key)!.push(s)
	}
	const named = [...groups].filter(([k]) => k !== '')
	const none = groups.get('')
	return none ? [...named, ['', none]] : named
}

/** The search of the list: every word (split by spaces or "+") in id, name, layer, group, criticality, state, tags or protocols */
export const matches = (service: ServiceStatus, search: string, lang = 'en'): boolean => {
	const words = search.toLowerCase().split(/[\s+]+/).filter(Boolean)
	if (!words.length) return true
	const hay = [service.id, service.name, textOf(service.description, lang), service.layer ?? '', textOf(service.layerName, lang), service.group ?? '', service.criticality ?? '', service.workload.state, ...service.tags, ...service.protocols ?? []].join(' ').toLowerCase()
	return words.every(w => hay.includes(w))
}
