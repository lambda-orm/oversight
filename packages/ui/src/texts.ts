// The texts of the elements, by language (docs/OVERSIGHT.md §12: the UI translates itself; the configuration's texts come
// translated or as they are).
const TEXTS = {
	en: {
		site: 'Site', stages: 'Stages', search: 'Search', refresh: 'Refresh', loading: 'Loading…', noServices: 'No services',
		service: 'Service', layer: 'Layer', state: 'State', replicas: 'Replicas', needs: 'Needs', remote: 'remote',
		otherLayer: 'No layer', undeclared: 'Not in the catalog', platform: 'Platform', unreachable: "Can't reach oversight",
		running: 'running', starting: 'starting', stopped: 'stopped', blocked: 'blocked', degraded: 'degraded', missing: 'missing', unknown: 'unknown'
	},
	es: {
		site: 'Sitio', stages: 'Stages', search: 'Buscar', refresh: 'Actualizar', loading: 'Cargando…', noServices: 'Sin servicios',
		service: 'Servicio', layer: 'Capa', state: 'Estado', replicas: 'Réplicas', needs: 'Necesita', remote: 'remoto',
		otherLayer: 'Sin capa', undeclared: 'Fuera del catálogo', platform: 'Plataforma', unreachable: 'No se alcanza oversight',
		running: 'en marcha', starting: 'arrancando', stopped: 'detenido', blocked: 'bloqueado', degraded: 'degradado', missing: 'no existe', unknown: 'desconocido'
	}
} as const

export type TextKey = keyof typeof TEXTS.en

export const t = (lang: string, key: TextKey): string => {
	const base = lang.split('-')[0] as keyof typeof TEXTS
	return (TEXTS[base] ?? TEXTS.en)[key]
}
