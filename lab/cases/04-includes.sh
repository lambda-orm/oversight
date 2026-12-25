# Several nested includes: customers with their nation and region, and their orders with their lines, parts and suppliers
q 'Customers.filter(p => p.custKey >= from && p.custKey < to).include(p => [p.nation.include(n => n.region), p.orders.include(o => o.lineItems.include(l => [l.part, l.supplier.include(s => s.nation)]))])' \
  '{"from": 1, "to": 5}'
