# dgw, the terminal client of the Data Gateway, and what the cases need. The cases are mounted, never baked in
FROM golang:1.25-alpine AS build
ARG DGW_VERSION=v0.7.0
RUN CGO_ENABLED=0 go install github.com/lambda-orm/data-gateway/packages/cli/cmd/dgw@${DGW_VERSION}

FROM alpine:3.22
RUN apk add --no-cache bash
COPY --from=build /go/bin/dgw /usr/local/bin/dgw
USER nobody
ENV HOME=/tmp
# it waits for `./run`; sh as PID 1 would ignore the TERM of a stop
CMD ["sh", "-c", "trap exit TERM; sleep infinity & wait"]
