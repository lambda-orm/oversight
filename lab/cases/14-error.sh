# An error on purpose: a property that doesn't exist (a 400; its trace is in Grafana)
if q 'Customers.filter(p => p.surname == name)' '{"name": "x"}'; then echo "it should have failed" >&2; false; else echo "── it failed, as expected"; fi
