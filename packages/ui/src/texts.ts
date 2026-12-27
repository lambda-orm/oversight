// The texts of the elements, by language (docs/OVERSIGHT.md §12: the UI translates itself; the configuration's texts come
// translated or as they are).
const TEXTS = {
	en: {
		site: 'Site', search: 'Search', refresh: 'Refresh', loading: 'Loading…', noServices: 'No services',
		service: 'Service', layer: 'Layer', state: 'State', replicas: 'Replicas', needs: 'Needs', remote: 'remote',
		otherLayer: 'No layer', undeclared: 'Not in the catalog', platform: 'Platform', unreachable: "Can't reach oversight",
		running: 'running', starting: 'starting', stopped: 'stopped', blocked: 'blocked', degraded: 'degraded', missing: 'missing', unknown: 'unknown',
		start: 'Start', stop: 'Stop', restart: 'Restart', confirm: 'Confirm', cancel: 'Cancel', done: 'Done',
		instances: 'Instances', health: 'Health', restarts: 'Restarts', networks: 'Networks', belongs: 'Belongs to', volumes: 'Volumes', readOnly: 'read only', dependencies: 'Dependencies',
		access: 'Access', open: 'Open', openIn: 'Open in', ports: 'Ports', logs: 'Logs', lines: 'lines', follow: 'Follow', noLogs: 'No lines', protected: 'protected',
		criticality: 'Criticality', group: 'Group', platform2: 'Platform', stoppedOnPurpose: 'stopped on purpose',
		select: 'Pick a service to see it', close: 'Close', required: 'required', none: 'none',
		source: 'Source', platformLogs: 'platform', since: 'Since', contains: 'Contains', last: 'last',
		resources: 'Resources', cpu: 'CPU', memory: 'Memory', network: 'Network', disk: 'Disk', pids: 'Processes',
		metrics: 'Metrics', noData: 'No data', of: 'of', received: 'in', sent: 'out', read: 'read', written: 'written',
		services: 'Services', hosts: 'Hosts', host: 'Host', os: 'OS', kernel: 'Kernel', architecture: 'Architecture',
		cpus: 'CPUs', runtime: 'Runtime', labels: 'Labels', total: 'Total', noHosts: 'No hosts', notRunning: 'Not running',
		byCpu: 'by CPU', byMemory: 'by memory', used: 'used by the services', observability: 'Observability',
		hp_cpu: 'CPU', hp_load: 'Load (1, 5, 15 min)', hp_memory: 'Memory', hp_memoryUsed: 'Memory used', hp_swap: 'Swap',
		hp_diskIo: 'Disk I/O', hp_filesystem: 'Filesystems (used)', hp_network: 'Network',
		diagram: 'Diagram', zoomIn: 'Zoom in', zoomOut: 'Zoom out', fit: 'Fit', png: 'Download as PNG', edit: 'Edit',
		undo: 'Undo', redo: 'Redo', auto: 'auto', column: 'Column', row: 'Row', width: 'Width', height: 'Height',
		vertical: 'Vertical', horizontal: 'Horizontal', allVertical: 'All vertical', allHorizontal: 'All horizontal',
		toVertical: 'Its services one under another', toHorizontal: 'Its services side by side', resizeGroup: 'Drag to size it',
		discard: 'The changes of the diagram are not saved. Leave them?',
		arrangeHint: 'Drag a group to its place and its corner to size it; its icon turns it. The services move inside their group; drag a link to bend it, double-click a bend to remove it.',
		automatic: 'Automatic arrangement', save: 'Save', saved: 'Saved', view: 'View', role: 'Seen by', everyRole: 'Everybody',
		savedLayout: 'Arranged and saved', autoLayout: 'Arranged automatically', optionalLink: 'optional',
		history: 'History', current: 'Current', all: 'All', nothing: 'None', range: 'Range', table: 'Table', average: 'Average',
		lastValue: 'Last', maximum: 'Maximum', timeUp: 'Time up', up: 'up', down: 'down', unanswered: 'No answer for', m_containerCpu: 'CPU (cores)', m_containerMemory: 'Memory', m_containerNetwork: 'Network (in + out)',
		m_containerDiskIo: 'Disk I/O', m_httpRate: 'HTTP requests', m_httpErrors: 'HTTP 5xx errors', m_httpP95: 'HTTP latency p95',
		m_cpu: 'CPU (process, OTLP)', m_memory: 'Memory (process, OTLP)', m_up: 'Up',
		relations: 'Relations', details: 'Details', dependsOn: 'Depends on', usedBy: 'Used by', links: 'Links', attributes: 'Attributes', tags: 'Tags',
		information: 'Information', repositoryUrl: 'Repository', siteUrl: 'Web site', wikiUrl: 'Wiki', license: 'License', protocols: 'Protocols',
		copy: 'Copy', copiedText: 'Copied', healthy: 'healthy', unhealthy: 'unhealthy', resizePanel: 'Drag to change its width; double-click to put it back',
		r_calls: 'calls', r_reads: 'reads', r_writes: 'writes', r_publishes: 'publishes',
		overview: 'Summary', traces: 'Traces', alerts: 'Alerts', level_critical: 'critical', level_warning: 'warning', level_info: 'info', silenced: 'silenced', moreAbout: 'More about it', noAlerts: 'Nothing fires now', noAlertsSource: 'No source of alerts', looseAlerts: 'Of no known service', properties: 'Properties', workload: 'Workload', container: 'Container', name: 'Name',
		ready: 'ready', notSupervised: 'not supervised', notInStage: 'not in this stage', sources: 'Where it runs', noOps: 'Needs an oversight-ops', minDuration: 'Minimum duration',
		anyDuration: 'Any duration', errorsOnly: 'Errors only', tracesFound: 'traces', noTraces: 'No traces in this range',
		time: 'Time', operation: 'Operation', duration: 'Duration', spans: 'Spans', status: 'Status', errorsShort: 'errors',
		backToTraces: 'Traces', started: 'Started', offset: 'Offset', noTracesSource: 'No traces source', between: 'Only between services', callsBetween: 'Calls between services', calls: 'calls', noCalls: 'No service calls another in these traces', path: 'Services', unknownCaller: 'caller without traces', unknownCallerHint: 'It called without sending its own span: who it is, the trace doesn\'t say', onlyCall: 'Only the ones with', unread: 'Without traces', healthChecks: 'Health checks'
	},
	es: {
		site: 'Sitio', search: 'Buscar', refresh: 'Actualizar', loading: 'Cargando…', noServices: 'Sin servicios',
		service: 'Servicio', layer: 'Capa', state: 'Estado', replicas: 'Réplicas', needs: 'Necesita', remote: 'remoto',
		otherLayer: 'Sin capa', undeclared: 'Fuera del catálogo', platform: 'Plataforma', unreachable: 'No se alcanza oversight',
		running: 'en marcha', starting: 'arrancando', stopped: 'detenido', blocked: 'bloqueado', degraded: 'degradado', missing: 'no existe', unknown: 'desconocido',
		start: 'Arrancar', stop: 'Detener', restart: 'Reiniciar', confirm: 'Confirmar', cancel: 'Cancelar', done: 'Hecho',
		instances: 'Instancias', health: 'Salud', restarts: 'Reinicios', networks: 'Redes', belongs: 'Pertenece a', volumes: 'Volúmenes', readOnly: 'solo lectura', dependencies: 'Dependencias',
		access: 'Accesos', open: 'Abrir', openIn: 'Abrir en', ports: 'Puertos', logs: 'Logs', lines: 'líneas', follow: 'Seguir', noLogs: 'Sin líneas', protected: 'protegido',
		criticality: 'Criticidad', group: 'Grupo', platform2: 'Plataforma', stoppedOnPurpose: 'detenido a propósito',
		select: 'Elige un servicio para verlo', close: 'Cerrar', required: 'necesaria', none: 'ninguna',
		source: 'Origen', platformLogs: 'plataforma', since: 'Desde', contains: 'Contiene', last: 'últimos',
		resources: 'Recursos', cpu: 'CPU', memory: 'Memoria', network: 'Red', disk: 'Disco', pids: 'Procesos',
		metrics: 'Métricas', noData: 'Sin datos', of: 'de', received: 'entrada', sent: 'salida', read: 'leído', written: 'escrito',
		services: 'Servicios', hosts: 'Hosts', host: 'Host', os: 'SO', kernel: 'Kernel', architecture: 'Arquitectura',
		cpus: 'CPUs', runtime: 'Runtime', labels: 'Etiquetas', total: 'Total', noHosts: 'Sin hosts', notRunning: 'No está en marcha',
		byCpu: 'por CPU', byMemory: 'por memoria', used: 'usado por los servicios', observability: 'Observabilidad',
		hp_cpu: 'CPU', hp_load: 'Carga (1, 5, 15 min)', hp_memory: 'Memoria', hp_memoryUsed: 'Memoria usada', hp_swap: 'Swap',
		hp_diskIo: 'E/S de disco', hp_filesystem: 'Sistemas de archivos (usado)', hp_network: 'Red',
		diagram: 'Diagrama', zoomIn: 'Acercar', zoomOut: 'Alejar', fit: 'Ajustar', png: 'Descargar como PNG', edit: 'Editar',
		undo: 'Deshacer', redo: 'Rehacer', auto: 'auto', column: 'Columna', row: 'Fila', width: 'Ancho', height: 'Alto',
		vertical: 'Vertical', horizontal: 'Horizontal', allVertical: 'Todos verticales', allHorizontal: 'Todos horizontales',
		toVertical: 'Sus servicios uno debajo de otro', toHorizontal: 'Sus servicios uno al lado de otro', resizeGroup: 'Arrastrá para darle tamaño',
		discard: 'Los cambios del diagrama no están guardados. ¿Los dejás?',
		arrangeHint: 'Arrastrá un grupo a su lugar y su esquina para darle tamaño; su ícono lo gira. Los servicios se mueven dentro de su grupo; arrastrá un enlace para doblarlo, doble clic en un quiebre para quitarlo.',
		automatic: 'Disposición automática', save: 'Guardar', saved: 'Guardado', view: 'Vista', role: 'Como la ve', everyRole: 'Todos',
		savedLayout: 'Acomodado y guardado', autoLayout: 'Acomodado automáticamente', optionalLink: 'opcional',
		history: 'Histórico', current: 'Actual', all: 'Mostrar todo', nothing: 'Quitar todo', range: 'Rango', table: 'Tabla', average: 'Promedio',
		lastValue: 'Último', maximum: 'Máximo', timeUp: 'Tiempo arriba', up: 'arriba', down: 'caído', unanswered: 'Sin respuesta para', m_containerCpu: 'CPU (núcleos)', m_containerMemory: 'Memoria', m_containerNetwork: 'Red (entrada + salida)',
		m_containerDiskIo: 'E/S de disco', m_httpRate: 'Pedidos HTTP', m_httpErrors: 'Errores HTTP 5xx', m_httpP95: 'Latencia HTTP p95',
		m_cpu: 'CPU (proceso, OTLP)', m_memory: 'Memoria (proceso, OTLP)', m_up: 'Arriba',
		relations: 'Relaciones', details: 'Detalles', dependsOn: 'Depende de', usedBy: 'Lo usan', links: 'Enlaces', attributes: 'Atributos', tags: 'Etiquetas',
		information: 'Información', repositoryUrl: 'Repositorio', siteUrl: 'Sitio web', wikiUrl: 'Wiki', license: 'Licencia', protocols: 'Protocolos',
		copy: 'Copiar', copiedText: 'Copiado', healthy: 'correcta', unhealthy: 'con fallas', resizePanel: 'Arrastrá para cambiar el ancho; doble clic para volver al original',
		r_calls: 'llama', r_reads: 'lee', r_writes: 'escribe', r_publishes: 'publica',
		overview: 'Resumen', traces: 'Trazas', alerts: 'Alertas', level_critical: 'crítica', level_warning: 'aviso', level_info: 'información', silenced: 'silenciada', moreAbout: 'Más sobre esto', noAlerts: 'No hay alertas activas', noAlertsSource: 'Sin fuente de alertas', looseAlerts: 'De ningún servicio conocido', properties: 'Propiedades', workload: 'Carga', container: 'Contenedor', name: 'Nombre',
		ready: 'listas', notSupervised: 'no supervisado', notInStage: 'no está en este stage', sources: 'Dónde corre', noOps: 'Necesita un oversight-ops', minDuration: 'Duración mínima',
		anyDuration: 'Cualquier duración', errorsOnly: 'Solo errores', tracesFound: 'trazas', noTraces: 'Sin trazas en este rango',
		time: 'Hora', operation: 'Operación', duration: 'Duración', spans: 'Spans', status: 'Estado', errorsShort: 'errores',
		backToTraces: 'Trazas', started: 'Inicio', offset: 'Desde el inicio', noTracesSource: 'Sin fuente de trazas', between: 'Solo entre servicios', callsBetween: 'Llamados entre servicios', calls: 'llamados', noCalls: 'En estas trazas ningún servicio llama a otro', path: 'Servicios', unknownCaller: 'llamador sin trazas', unknownCallerHint: 'Llamó sin enviar su propio tramo: la traza no dice quién es', onlyCall: 'Solo las que tienen', unread: 'Sin trazas', healthChecks: 'Health checks'
	}
} as const

export type TextKey = keyof typeof TEXTS.en

/** A services' preset's title (`m_<preset>`), else its name */
export const presetTitle = (lang: string, preset: string): string => {
	const base = lang.split('-')[0] as keyof typeof TEXTS
	const texts = (TEXTS[base] ?? TEXTS.en) as Record<string, string>
	return texts[`m_${preset}`] ?? preset
}

/** A host preset's title (`hp_<preset>`), else its name */
export const hostPresetTitle = (lang: string, preset: string): string => {
	const base = lang.split('-')[0] as keyof typeof TEXTS
	const texts = (TEXTS[base] ?? TEXTS.en) as Record<string, string>
	return texts[`hp_${preset}`] ?? preset
}

export const t = (lang: string, key: TextKey): string => {
	const base = lang.split('-')[0] as keyof typeof TEXTS
	return (TEXTS[base] ?? TEXTS.en)[key]
}
