# Many rows with includes: 15000 customers, with all their orders and all their lines (CUSTOMERS=150000 ./run 20)
many stream "Customers.filter(p => p.custKey <= ${CUSTOMERS:-15000}).include(p => [p.nation, p.orders.include(o => o.lineItems)])"
