# Concurrency with includes: 1000 trees of customers, 16 at the same time (CALLS=5000 PARALLEL=32 ./run 12)
next() {
  echo 'Customers.filter(p => p.custKey >= from && p.custKey < to).include(p => [p.nation.include(n => n.region), p.orders.include(o => o.lineItems.include(l => [l.part, l.supplier]))])'
  echo "{\"from\": $(($1 * 7 % 1490 + 1)), \"to\": $(($1 * 7 % 1490 + 6))}"
}
parallel "${CALLS:-1000}" "${PARALLEL:-16}" next
