// Which services of the domain a source has, and what it calls each one (its `mapping`), without DOM.
import type { Source } from '@lambdaorm/oversight-ui'

/** `found`: the ones it is found with; `named`: a mapping of the definition; `own`: written in the source */
export type MappingKind = 'found' | 'named' | 'own'
/** Service → what the source calls it; null, the same */
export type Services = Record<string, string | null>

export const kindOf = (source: Source): MappingKind => source.mapping == null ? 'found' : typeof source.mapping === 'string' ? 'named' : 'own'

/** The ones written in the source */
export const servicesOf = (source: Source): Services => {
	const services = (source.mapping as { services?: Services | string[] } | undefined)?.services
	if (Array.isArray(services)) return Object.fromEntries(services.map(name => [name, null]))
	return typeof source.mapping === 'object' ? services ?? {} : {}
}

export const withServices = (source: Source, services: Services): Source => ({ ...source, mapping: { ...typeof source.mapping === 'object' ? source.mapping : {}, services } })

/** The same with a mapping of the definition, or none */
export const withNamed = (source: Source, name?: string): Source => {
	const { mapping: _, ...rest } = source
	return (name ? { ...rest, mapping: name } : rest) as Source
}

/** With a service that is there or not, and its name there: empty, the same */
export const withService = (source: Source, service: string, has: boolean, called = ''): Source => {
	const services = { ...servicesOf(source) }
	if (has) services[service] = called.trim() || null
	else delete services[service]
	return withServices(source, services)
}

/** What a mapping begins with: the services that are there by their own name */
export const begun = (services: string[], workloads: string[]): Services => Object.fromEntries(services.filter(s => workloads.includes(s)).map(s => [s, null]))
