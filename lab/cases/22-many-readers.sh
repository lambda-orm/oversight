# Many large reads at the same time: 8 readers of 250000 lines each (READERS=16 ROWS=500000 ./run 22)
readers=${READERS:-8} rows=${ROWS:-250000} status=0 pids=()
started=$(now)
for _ in $(seq "$readers"); do many stream "LineItems.page(1, $rows)" | tail -1 & pids+=($!); done
for pid in "${pids[@]}"; do wait "$pid" || status=1; done
elapsed=$(($(now) - started))
echo
echo "$readers readers: the last one ended after $elapsed ms"
[ $status = 0 ]
