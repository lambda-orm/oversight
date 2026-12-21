// The texts of the elements, by language (docs/OVERSIGHT.md §12: the UI translates itself; the configuration's texts come
// translated or as they are).
const TEXTS = {
	en: {
		site: 'Site', stages: 'Stages', search: 'Search', refresh: 'Refresh', loading: 'Loading…', noServices: 'No services',
		service: 'Service', layer: 'Layer', state: 'State', replicas: 'Replicas', needs: 'Needs', remote: 'remote',
		otherLayer: 'No layer', undeclared: 'Not in the catalog', platform: 'Platform', unreachable: "Can't reach oversight",
		running: 'running', starting: 'starting', stopped: 'stopped', blocked: 'blocked', degraded: 'degraded', missing: 'missing', unknown: 'unknown',
		start: 'Start', stop: 'Stop', restart: 'Restart', confirm: 'Confirm', cancel: 'Cancel', done: 'Done',
		instances: 'Instances', health: 'Health', restarts: 'Restarts', networks: 'Networks', dependencies: 'Dependencies',
		ports: 'Ports', logs: 'Logs', lines: 'lines', follow: 'Follow', noLogs: 'No lines', protected: 'protected',
		criticality: 'Class', group: 'Group', platform2: 'Platform', stoppedOnPurpose: 'stopped on purpose',
		select: 'Pick a service to see it', close: 'Close', required: 'required', none: 'none'
	},
	es: {
		site: 'Sitio', stages: 'Stages', search: 'Buscar', refresh: 'Actualizar', loading: 'Cargando…', noServices: 'Sin servicios',
		service: 'Servicio', layer: 'Capa', state: 'Estado', replicas: 'Réplicas', needs: 'Necesita', remote: 'remoto',
		otherLayer: 'Sin capa', undeclared: 'Fuera del catálogo', platform: 'Plataforma', unreachable: 'No se alcanza oversight',
		running: 'en marcha', starting: 'arrancando', stopped: 'detenido', blocked: 'bloqueado', degraded: 'degradado', missing: 'no existe', unknown: 'desconocido',
		start: 'Arrancar', stop: 'Detener', restart: 'Reiniciar', confirm: 'Confirmar', cancel: 'Cancelar', done: 'Hecho',
		instances: 'Instancias', health: 'Salud', restarts: 'Reinicios', networks: 'Redes', dependencies: 'Dependencias',
		ports: 'Puertos', logs: 'Logs', lines: 'líneas', follow: 'Seguir', noLogs: 'Sin líneas', protected: 'protegido',
		criticality: 'Clase', group: 'Grupo', platform2: 'Plataforma', stoppedOnPurpose: 'detenido a propósito',
		select: 'Elige un servicio para verlo', close: 'Cerrar', required: 'necesaria', none: 'ninguna'
	}
} as const

export type TextKey = keyof typeof TEXTS.en

export const t = (lang: string, key: TextKey): string => {
	const base = lang.split('-')[0] as keyof typeof TEXTS
	return (TEXTS[base] ?? TEXTS.en)[key]
}
