# TPC-H Q3: the ten orders not shipped yet with the largest revenue
q -o table 'LineItems.filter(p => p.order.customer.mktSegment == segment && p.order.orderDate < day && p.shipDate > day).map(p => ({ orderKey: p.orderKey, revenue: sum(p.extendedPrice * (1 - p.discount)), orderDate: p.order.orderDate, shipPriority: p.order.shipPriority })).sort(p => [desc(p.revenue), p.orderDate]).page(1, 10)' \
  '{"segment": "BUILDING", "day": "1995-03-15"}'
