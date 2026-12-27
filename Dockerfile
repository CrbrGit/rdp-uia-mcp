# Runtime image. Expects the compiled program in dist/<arch>/ (see .github/workflows/build.yml).
FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
ARG TARGETARCH
COPY --chmod=755 dist/${TARGETARCH}/rdp-uia-mcp /usr/local/bin/rdp-uia-mcp
COPY LICENSE dist/${TARGETARCH}/THIRD-PARTY-LICENSES.txt /usr/share/doc/rdp-uia-mcp/
ENV HOME=/home/app
WORKDIR /home/app
USER 1000:1000
ENTRYPOINT ["rdp-uia-mcp"]
