const TEXTS = {
	en: {
		networks: 'Networks', volumes: 'Volumes', onPlatform: 'On the platform', deployment: 'Deployment', observability: 'Observability', kind: 'Kind', send: 'Send', connect: 'Connect', disconnect: 'Disconnect', connected: 'connected', closed: 'closed', headers: 'Headers', headersHint: 'One per line: Name: value', body: 'Body', answer: 'Answer', operation: 'Operation of its API', credential: 'Credential', ofConnection: 'The token of the connection',
		otherToken: 'Another token', noToken: 'None', message: 'Message', subprotocols: 'Subprotocols', clear: 'Clear', tools: 'Tools', resources: 'Resources', prompts: 'Prompts', args: 'Arguments (JSON)', call: 'Call', cut: 'Only the beginning is shown', badJson: 'Not a JSON object',
		connections: 'Connections', newConnection: 'New connection', editConnection: 'Edit the connection', add: 'Add', save: 'Save', cancel: 'Cancel', close: 'Close', name: 'Name', url: 'URL of the oversight', urlHint: 'As the IDE reaches it, not the browser',
		opsUrl: 'URL of its oversight-ops', opsHint: 'Optional: logs, metrics and traces', token: 'Token', tokenHint: 'If it asks for one', tokenKept: 'Empty: the one it has', remember: 'Remember the token in this browser',
		none: 'Add a connection to an oversight with the + of the bar.', pick: 'Pick something in the tree to open it.', remove: 'Remove', removeAsk: 'Remove the connection? Its token is forgotten too.', refresh: 'Refresh',
		panel: 'Show or hide the tree', theme: 'Theme', light: 'Light', dark: 'Dark', language: 'Language', badUrl: 'Not an http(s) URL', preferences: 'Preferences', about: 'About', resize: 'Drag to change its width',
		services: 'Services', views: 'Views', sources: 'Sources', stages: 'Stages', hosts: 'Hosts', nodes: 'Nodes', byDefault: 'default', active: 'active', notInStage: 'not used by this stage',
		adapter: 'Adapter', signals: 'Signals', mapping: 'Mapping', address: 'Address', usedBy: 'Stages that use it', state: 'State', inUse: 'in use', title: 'Title', description: 'Description', gone: 'It is no longer there.',
		stageHint: 'The stage is chosen when oversight starts: --stage or OVERSIGHT_STAGE.', loading: 'Loading…', closeOthers: 'Close the others', closeAll: 'Close all', discard: 'The changes of the diagram are not saved. Leave them?',
		license: 'License', source: 'Source code', aboutText: 'What runs, how it is related and how it is doing.'
	},
	es: {
		networks: 'Redes', volumes: 'Volúmenes', onPlatform: 'En la plataforma', deployment: 'Despliegue', observability: 'Observabilidad', kind: 'Tipo', send: 'Enviar', connect: 'Conectar', disconnect: 'Desconectar', connected: 'conectado', closed: 'cerrado', headers: 'Encabezados', headersHint: 'Uno por línea: Nombre: valor', body: 'Cuerpo', answer: 'Respuesta', operation: 'Operación de su API', credential: 'Credencial', ofConnection: 'El token de la conexión',
		otherToken: 'Otro token', noToken: 'Ninguna', message: 'Mensaje', subprotocols: 'Subprotocolos', clear: 'Limpiar', tools: 'Tools', resources: 'Resources', prompts: 'Prompts', args: 'Argumentos (JSON)', call: 'Llamar', cut: 'Se muestra solo el principio', badJson: 'No es un objeto JSON',
		connections: 'Conexiones', newConnection: 'Nueva conexión', editConnection: 'Editar la conexión', add: 'Agregar', save: 'Guardar', cancel: 'Cancelar', close: 'Cerrar', name: 'Nombre', url: 'URL del oversight', urlHint: 'Como lo alcanza el IDE, no el navegador',
		opsUrl: 'URL de su oversight-ops', opsHint: 'Opcional: logs, métricas y trazas', token: 'Token', tokenHint: 'Si lo pide', tokenKept: 'Vacío: el que ya tiene', remember: 'Recordar el token en este navegador',
		none: 'Agregá una conexión a un oversight con el + de la barra.', pick: 'Elegí algo del árbol para abrirlo.', remove: 'Quitar', removeAsk: '¿Quitar la conexión? También se olvida su token.', refresh: 'Actualizar',
		panel: 'Mostrar u ocultar el árbol', theme: 'Tema', light: 'Claro', dark: 'Oscuro', language: 'Idioma', badUrl: 'No es una URL http(s)', preferences: 'Preferencias', about: 'Acerca de', resize: 'Arrastrá para cambiar el ancho',
		services: 'Servicios', views: 'Vistas', sources: 'Sources', stages: 'Stages', hosts: 'Hosts', nodes: 'Nodos', byDefault: 'por defecto', active: 'activo', notInStage: 'este stage no lo usa',
		adapter: 'Adaptador', signals: 'Señales', mapping: 'Mapping', address: 'Dirección', usedBy: 'Stages que lo usan', state: 'Estado', inUse: 'en uso', title: 'Título', description: 'Descripción', gone: 'Ya no existe.',
		stageHint: 'El stage se elige al arrancar oversight: --stage u OVERSIGHT_STAGE.', loading: 'Cargando…', closeOthers: 'Cerrar las demás', closeAll: 'Cerrar todas', discard: 'Los cambios del diagrama no están guardados. ¿Los dejás?',
		license: 'Licencia', source: 'Código fuente', aboutText: 'Qué corre, cómo se relaciona y cómo está.'
	}
} as const

export type Lang = keyof typeof TEXTS
export type TextKey = keyof typeof TEXTS.en
export const t = (lang: Lang, key: TextKey): string => (TEXTS[lang] ?? TEXTS.en)[key]
