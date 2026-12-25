# Streaming: 50000 lines as the gateway reads them, without holding them in memory
query='LineItems.map(p => [p.orderKey, p.lineNumber, p.quantity, p.extendedPrice, p.shipDate]).page(1, 50000)'
printf '\n%s\n\n' "$query"
started=$(now)
# the first three rows, and the count of all of them
dgw stream "$query" | awk 'NR <= 3 { print } NR == 4 { print "…" } END { print "── " NR " rows"; exit NR != 50000 }' && echo "── $(($(now) - started)) ms"
