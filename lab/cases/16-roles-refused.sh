# Roles: what each one can't do, refused with a 403
status=0
refused as seller 'Orders.page(1, 1)' || status=1                                                      # not in its role
refused as seller 'Suppliers.page(1, 1)' || status=1                                                   # not in its view
refused as analyst 'Orders.updateAll(p => ({ totalPrice: 0 })).filter(p => p.orderKey == 1)' || status=1    # only reads
refused as supplier 'PartSupps.updateAll(p => ({ supplyCost: 0 })).filter(p => p.suppKey == 7)' || status=1  # only its stock
refused as customer 'Customers.updateAll(p => ({ phone: phone })).filter(p => p.custKey == 8)' '{"phone": "x"}' || status=1  # another customer
[ $status = 0 ]
