# Stage 1: Build
FROM rust:1.74 as builder
WORKDIR /usr/src/hpc-proctap
COPY . .
RUN cargo build --release

# Stage 2: Run
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y wget tar && \
    ARCH=$(uname -m) && \
    if [ "$ARCH" = "x86_64" ]; then \
        PYSPY_ARCH="x86_64-unknown-linux-musl"; \
    elif [ "$ARCH" = "aarch64" ]; then \
        PYSPY_ARCH="aarch64-unknown-linux-gnu"; \
    else \
        echo "Unsupported architecture: $ARCH" && exit 1; \
    fi && \
    wget "https://github.com/benfred/py-spy/releases/download/v0.3.14/py-spy-v0.3.14-${PYSPY_ARCH}.tar.gz" && \
    tar -xzf "py-spy-v0.3.14-${PYSPY_ARCH}.tar.gz" -C /usr/local/bin && \
    rm "py-spy-v0.3.14-${PYSPY_ARCH}.tar.gz" && \
    apt-get purge -y wget tar && apt-get autoremove -y && rm -rf /var/lib/apt/lists/*

COPY --from=builder /usr/src/hpc-proctap/target/release/hpc-stacktap /usr/local/bin/hpc-stacktap
ENTRYPOINT ["/usr/local/bin/hpc-stacktap"]
