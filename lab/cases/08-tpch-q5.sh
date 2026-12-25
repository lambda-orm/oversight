# TPC-H Q5: the revenue of each nation of a region from its own suppliers (six tables)
q -o table 'LineItems.filter(p => p.supplier.nationKey == p.order.customer.nationKey && p.supplier.nation.region.name == region && p.order.orderDate >= since && p.order.orderDate < until).map(p => ({ nation: p.supplier.nation.name, revenue: sum(p.extendedPrice * (1 - p.discount)) })).sort(p => desc(p.revenue))' \
  '{"region": "ASIA", "since": "1994-01-01", "until": "1995-01-01"}'
