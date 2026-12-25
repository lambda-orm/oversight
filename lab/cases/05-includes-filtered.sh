# Includes with their own filter, columns and order
q 'Customers.filter(p => p.custKey < to).include(p => [p.nation.map(n => n.name), p.orders.filter(o => o.orderStatus == status).include(o => o.lineItems.filter(l => l.quantity >= quantity).map(l => [l.lineNumber, l.quantity, l.extendedPrice])).map(o => [o.orderDate, o.totalPrice]).sort(o => desc(o.totalPrice))]).map(p => [p.name, p.acctBal])' \
  '{"to": 5, "status": "F", "quantity": 30}'
