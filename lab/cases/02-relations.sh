# Columns and filters through the relations: λORM writes the joins
q -o table 'Orders.filter(p => p.customer.nation.region.name == region && p.orderDate >= since).map(p => ({ order: p.orderKey, date: p.orderDate, total: p.totalPrice, customer: p.customer.name, nation: p.customer.nation.name })).sort(p => desc(p.total)).page(1, 10)' \
  '{"region": "EUROPE", "since": "1998-01-01"}'
