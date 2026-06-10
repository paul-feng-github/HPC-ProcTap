FROM debian:bookworm-slim
COPY --chmod=755 hpc-stacktap-arm64 /usr/local/bin/hpc-stacktap
COPY --chmod=755 py-spy /usr/local/bin/py-spy
ENTRYPOINT ["/usr/local/bin/hpc-stacktap"]
