# Writes: inserts an order with its lines, changes it, reads it and deletes it
# 8 follows no order of TPC-H: its keys are 1 to 7 and 32 of each 32
data='{"key": 8}'
clean() {
  dgw execute 'LineItems.delete().filter(p => p.orderKey == key)' -d "$data" > /dev/null &&
    dgw execute 'Orders.delete().filter(p => p.orderKey == key)' -d "$data" > /dev/null
}
clean || exit 1     # what an interrupted run left
line() { echo "{\"orderKey\": 8, \"partKey\": 1, \"suppKey\": $2, \"lineNumber\": $1, \"quantity\": 1, \"extendedPrice\": 100, \"discount\": 0, \"tax\": 0, \"returnFlag\": \"N\", \"lineStatus\": \"O\", \"shipDate\": \"1998-01-02\", \"commitDate\": \"1998-01-03\", \"receiptDate\": \"1998-01-04\", \"shipInstruct\": \"NONE\", \"shipMode\": \"MAIL\", \"remark\": \"lab\"}"; }
status=0
q 'Orders.insert().include(p => p.lineItems)' "{\"orderKey\": 8, \"custKey\": 1, \"orderStatus\": \"O\", \"totalPrice\": 200, \"orderDate\": \"1998-01-01\", \"orderPriority\": \"1-URGENT\", \"clerk\": \"lab\", \"shipPriority\": 0, \"remark\": \"lab\", \"lineItems\": [$(line 1 2), $(line 2 2)]}" &&
  q 'Orders.updateAll(p => ({ totalPrice: price })).filter(p => p.orderKey == key)' '{"key": 8, "price": 250}' &&
  q 'Orders.filter(p => p.orderKey == key).include(p => p.lineItems.map(l => [l.lineNumber, l.quantity])).map(p => [p.orderKey, p.totalPrice])' "$data" || status=1
clean && echo "── deleted" || status=1
[ $status = 0 ]
