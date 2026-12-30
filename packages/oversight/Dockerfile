# oversight (image flaviorita/oversight): the daemon and its CLI, the telemetry reader (oversight-ops), the distribution's fragments in
# /etc/oversight/fragments and the examples in /usr/share/oversight/examples. The scenario is mounted, never baked in:
#   docker run -v ./scenario.yaml:/etc/oversight/config.yaml:ro -p 127.0.0.1:9480:9480 flaviorita/oversight
# Try it without a scenario of your own (the plant example, on the fake platform):
#   docker run -p 127.0.0.1:9480:9480 -e OVERSIGHT_CONFIG=/usr/share/oversight/examples/plant/scenario-plant.yaml flaviorita/oversight
# Build: docker build -t flaviorita/oversight:<version> packages/oversight
# Another architecture (docker buildx build --platform linux/arm64) is cross-compiled, never emulated: emulating it took
# ten times longer.
FROM --platform=$BUILDPLATFORM rust:1.99-bookworm AS build
ARG TARGETARCH
WORKDIR /src
COPY . .
RUN set -eu; \
	host="$(dpkg --print-architecture)"; arch="${TARGETARCH:-$host}"; \
	case "$arch" in \
		amd64) cpu=x86_64; package=x86-64-linux-gnu ;; \
		arm64) cpu=aarch64; package=aarch64-linux-gnu ;; \
		*) echo "no build for $arch" >&2; exit 1 ;; \
	esac; \
	target="$cpu-unknown-linux-gnu"; \
	if [ "$arch" != "$host" ]; then \
		apt-get update -qq; \
		apt-get install -y -qq --no-install-recommends "gcc-$package" "g++-$package" "libc6-dev-$arch-cross" > /dev/null; \
		rustup target add "$target"; \
		env="$(echo "$target" | tr - _)"; \
		export "CC_$env=$cpu-linux-gnu-gcc" "CXX_$env=$cpu-linux-gnu-g++" "AR_$env=$cpu-linux-gnu-ar"; \
		export "CARGO_TARGET_$(echo "$env" | tr a-z A-Z)_LINKER=$cpu-linux-gnu-gcc"; \
	fi; \
	cargo build --release --locked --bins --target "$target"; \
	cp "target/$target/release/oversight" "target/$target/release/oversight-ops" /usr/local/bin/

# distroless (Apache-2.0): glibc and CA certificates, no shell; nonroot. A platform that needs a socket (Docker) gets
# it mounted with its group (--group-add).
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /usr/local/bin/oversight /usr/local/bin/oversight-ops /usr/local/bin/
COPY fragments/ /etc/oversight/fragments/
COPY fragments/ /usr/share/oversight/fragments/
COPY examples/ /usr/share/oversight/examples/
COPY LICENSE THIRD_PARTY_LICENSES.txt THIRD_PARTY_NOTICES.md /usr/share/doc/oversight/
ENV OVERSIGHT_CONFIG=/etc/oversight/config.yaml OVERSIGHT_LISTEN=0.0.0.0:9480
EXPOSE 9480
HEALTHCHECK --interval=30s --timeout=3s CMD ["/usr/local/bin/oversight", "health"]
# the binary directly: SIGTERM reaches it, it stops between requests
ENTRYPOINT ["/usr/local/bin/oversight"]
CMD ["serve"]
LABEL org.opencontainers.image.source="https://github.com/lambda-orm/oversight" org.opencontainers.image.licenses="Elastic-2.0"
