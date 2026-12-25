# The plan of a query with includes: the SQL λORM would run, without running it
query='Customers.filter(p => p.custKey == key).include(p => [p.nation, p.orders.include(o => o.lineItems)])'
printf '\n%s\n\n' "$query"
dgw plan "$query"
