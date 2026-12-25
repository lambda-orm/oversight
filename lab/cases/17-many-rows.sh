# Many rows: up to a million lines with all their columns, streaming (ROWS=6000000 ./run 17)
many stream "LineItems.page(1, ${ROWS:-1000000})"
