# Concurrency: 5000 short queries, 32 at the same time (CALLS=20000 PARALLEL=64 ./run 11)
next() {
  case $(($1 % 4)) in
    0) echo 'Orders.filter(p => p.orderKey == key)'; echo "{\"key\": $((($1 % 1000) * 32 + 1))}" ;;
    1) echo 'Customers.filter(p => p.nationKey == nation).sort(p => desc(p.acctBal)).page(1, 20)'; echo "{\"nation\": $(($1 % 25))}" ;;
    2) echo 'Orders.filter(p => p.custKey == key).map(p => ({ status: p.orderStatus, orders: count(1), total: sum(p.totalPrice) }))'; echo "{\"key\": $(($1 % 1500 + 1))}" ;;
    3) echo 'Parts.filter(p => p.partKey >= from && p.partKey < to).map(p => [p.partKey, p.name, p.retailPrice])'; echo "{\"from\": $(($1 % 1900)), \"to\": $(($1 % 1900 + 50))}" ;;
  esac
}
parallel "${CALLS:-5000}" "${PARALLEL:-32}" next
