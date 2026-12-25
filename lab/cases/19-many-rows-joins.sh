# Many rows with joins: up to a million lines with their order, customer, nation, part and supplier (ROWS=… ./run 19)
many stream "LineItems.map(p => ({ order: p.orderKey, line: p.lineNumber, date: p.order.orderDate, customer: p.order.customer.name, nation: p.order.customer.nation.name, part: p.part.name, supplier: p.supplier.name, price: p.extendedPrice })).page(1, ${ROWS:-1000000})"
