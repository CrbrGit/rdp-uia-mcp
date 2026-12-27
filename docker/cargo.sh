#!/bin/sh
# Run cargo in the build container: docker/cargo.sh build --release
D=$(cd "$(dirname "$0")/.." && pwd)
exec docker run --rm --network host -u "$(id -u):$(id -g)" -e CARGO_HOME=/work/.cargo-home -e CARGO_BUILD_JOBS="${JOBS:-2}" -v "$D:/work" rdp-mcp-build cargo "$@"
