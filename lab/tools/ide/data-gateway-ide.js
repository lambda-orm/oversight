// The connection of the lab, unless the browser has it already (then, as the person left it)
(() => {
	const key = 'data-gateway-ide.connections'
	let list = []
	try { list = JSON.parse(localStorage.getItem(key)) ?? [] } catch { /* none yet */ }
	if (list.some(c => c.id === 'lab-tpch')) return
	// the address is the one the backend of the IDE reaches, in the network of the lab
	list.push({ id: 'lab-tpch', name: 'TPC-H', protocol: 'http', address: 'data-gateway:9292', kind: 'basic', header: 'X-Api-Key', user: 'administrator', secret: 'administrator', remember: true })
	localStorage.setItem(key, JSON.stringify(list))
})()
