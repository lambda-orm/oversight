# Many rows: the same lines, with only five columns: what each column costs (ROWS=… ./run 18)
many stream "LineItems.map(p => [p.orderKey, p.lineNumber, p.quantity, p.extendedPrice, p.shipDate]).page(1, ${ROWS:-1000000})"
