# Streaming or one answer: the same 500000 lines both ways: when the first row comes, and the total (ROWS=… ./run 21)
query="LineItems.page(1, ${ROWS:-500000})"
status=0
many stream "$query" || status=1
many execute "$query" || status=1
[ $status = 0 ]
