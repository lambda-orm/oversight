// The connection of the lab, unless the browser has it already (then, as the person left it)
(() => {
	const read = (key, empty) => { try { return JSON.parse(localStorage.getItem(key)) ?? empty } catch { return empty } }
	const list = read('oversight-ide.connections', [])
	if (list.some(c => c.id === 'lab')) return
	// the URLs are the ones the backend of the IDE reaches, in the network of the lab
	list.push({ id: 'lab', name: 'lab', url: 'http://oversight:9480', opsUrl: 'http://oversight-ops:9481', remember: true })
	localStorage.setItem('oversight-ide.connections', JSON.stringify(list))
	localStorage.setItem('oversight-ide.tokens', JSON.stringify({ ...read('oversight-ide.tokens', {}), lab: 'administrator' }))
})()
