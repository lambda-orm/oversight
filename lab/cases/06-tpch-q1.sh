# TPC-H Q1: totals of almost every line, by its return flag and status
q -o table 'LineItems.filter(p => p.shipDate <= until).map(p => ({ returnFlag: p.returnFlag, lineStatus: p.lineStatus, sumQty: sum(p.quantity), sumBase: sum(p.extendedPrice), sumDisc: sum(p.extendedPrice * (1 - p.discount)), sumCharge: sum(p.extendedPrice * (1 - p.discount) * (1 + p.tax)), avgQty: avg(p.quantity), avgPrice: avg(p.extendedPrice), avgDisc: avg(p.discount), orders: count(1) })).sort(p => [p.returnFlag, p.lineStatus])' \
  '{"until": "1998-09-02"}'
