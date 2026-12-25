# Roles: the same query as the owner, a seller, an analyst and a customer: other rows and other columns
query='Customers.filter(p => p.custKey == 7 || p.nationKey == 7).sort(p => p.custKey).page(1, 3)'
status=0
for user in administrator seller analyst customer; do as "$user" -o table "$query" || status=1; done
as clerk -o table 'Orders.map(p => ({ order: p.orderKey, clerk: p.clerk, status: p.orderStatus, customer: p.customer.name })).page(1, 3)' || status=1
as supplier -o table 'PartSupps.map(p => ({ supplier: p.suppKey, part: p.part.name, stock: p.availQty })).page(1, 3)' || status=1
[ $status = 0 ]
