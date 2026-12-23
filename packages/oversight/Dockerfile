# oversight (image flaviorita/oversight): the daemon and its CLI in one static binary, the distribution's fragments in
# /etc/oversight/fragments and the examples in /usr/share/oversight/examples. The scenario is mounted, never baked in:
#   docker run -v ./scenario.yaml:/etc/oversight/config.yaml:ro -p 127.0.0.1:9480:9480 flaviorita/oversight
# Try it without a scenario of your own (the plant example, on the fake platform):
#   docker run -p 127.0.0.1:9480:9480 -e OVERSIGHT_CONFIG=/usr/share/oversight/examples/plant/scenario-plant.yaml flaviorita/oversight
# Build: docker build -t flaviorita/oversight:<version> packages/oversight
FROM rust:1.99-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked --bin oversight \
	&& cp target/release/oversight /usr/local/bin/oversight

# distroless (Apache-2.0): glibc and CA certificates, no shell; nonroot. A platform that needs a socket (Docker) gets
# it mounted with its group (--group-add).
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /usr/local/bin/oversight /usr/local/bin/oversight
COPY fragments/ /etc/oversight/fragments/
COPY fragments/ /usr/share/oversight/fragments/
COPY examples/ /usr/share/oversight/examples/
ENV OVERSIGHT_CONFIG=/etc/oversight/config.yaml OVERSIGHT_LISTEN=0.0.0.0:9480
EXPOSE 9480
HEALTHCHECK --interval=30s --timeout=3s CMD ["/usr/local/bin/oversight", "health"]
# the binary directly: SIGTERM reaches it, it stops between requests
ENTRYPOINT ["/usr/local/bin/oversight"]
CMD ["serve"]
LABEL org.opencontainers.image.source="https://github.com/lambda-orm/oversight" org.opencontainers.image.licenses="Elastic-2.0"
