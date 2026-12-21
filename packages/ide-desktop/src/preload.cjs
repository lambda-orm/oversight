// The bridge of the page (sandboxed, CommonJS): only data, never ipcRenderer itself. viaProxy (packages/ide/src/proxy.ts)
// reads window.oversightDesktop.proxyBase: the local proxy of this run, with its token.
const { contextBridge, ipcRenderer } = require('electron')

const config = ipcRenderer.sendSync('oversight:config')
contextBridge.exposeInMainWorld('oversightDesktop', Object.freeze({
	proxyBase: config.proxyBase,
	version: config.version,
	platform: config.platform,
	checkForUpdates: () => ipcRenderer.invoke('oversight:check-updates')
}))
