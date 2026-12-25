const TEXTS = {
	en: { connections: 'Connections', add: 'Add', name: 'Name', url: 'URL of the oversight (as the IDE reaches it)', opsUrl: 'URL of its oversight-ops (optional: logs, metrics)', token: 'Token (if it asks for one)', remember: 'Remember the token', none: 'Add a connection to an oversight to see its services.', remove: 'Remove', panel: 'Show or hide the connections', theme: 'Theme', light: 'Light', dark: 'Dark', badUrl: 'Not an http(s) URL' },
	es: { connections: 'Conexiones', add: 'Agregar', name: 'Nombre', url: 'URL del oversight (como lo alcanza el IDE)', opsUrl: 'URL de su oversight-ops (opcional: logs, métricas)', token: 'Token (si lo pide)', remember: 'Recordar el token', none: 'Agregá una conexión a un oversight para ver sus servicios.', remove: 'Quitar', panel: 'Mostrar u ocultar las conexiones', theme: 'Tema', light: 'Claro', dark: 'Oscuro', badUrl: 'No es una URL http(s)' }
} as const

export type Lang = keyof typeof TEXTS
export const t = (lang: Lang, key: keyof typeof TEXTS.en) => (TEXTS[lang] ?? TEXTS.en)[key]
