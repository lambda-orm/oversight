# An include: an order with its customer and its lines
q 'Orders.filter(p => p.orderKey == key).include(p => [p.customer, p.lineItems])' '{"key": 1}'
