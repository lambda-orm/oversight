# A simple query: a filter, some columns, an order and a page
q -o table 'Customers.filter(p => p.mktSegment == segment && p.acctBal > min).map(p => [p.custKey, p.name, p.phone, p.acctBal]).sort(p => desc(p.acctBal)).page(1, 10)' \
  '{"segment": "BUILDING", "min": 5000}'
