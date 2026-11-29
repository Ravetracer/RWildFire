#!/bin/sh
# RWildFire - a fractal flame editor written in Rust
# Copyright (C) 2026 Christian Nielebock
# SPDX-License-Identifier: LGPL-3.0-or-later
#
# Runs cargo in the Linux build container (tools/release/linux.Dockerfile: Debian 12 with the
# ALSA headers), for machines where the system libraries cannot be installed:
#
#   tools/dcargo.sh build -p rwf-app -p rwf-cli
#   tools/dcargo.sh test --workspace -- --test-threads=8
#   tools/dcargo.sh clippy -p rwf-app --no-deps -- -A clippy::approx_constant -A clippy::eq_op
#
# The output goes to target/docker-dev (the binaries run on the host, they need glibc 2.36+).
# The container has no GPU: GPU tests skip or fail there. Uses 8 CPU cores (DCARGO_CPUS).
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
image=rwildfire-linux-build
cpus=${DCARGO_CPUS:-8}
docker build -q -t "$image" -f "$root/tools/release/linux.Dockerfile" "$root/tools/release" > /dev/null
cargo_home=${CARGO_HOME:-$HOME/.cargo}
# Created here so Docker does not create them owned by root.
mkdir -p "$cargo_home/registry" "$cargo_home/git" "$root/target/docker-dev"
tty=""
[ -t 0 ] && [ -t 1 ] && tty="-it"
exec docker run --rm $tty --cpus="$cpus" \
    --user "$(id -u):$(id -g)" \
    -e CARGO_HOME=/cargo -e HOME=/tmp -e CARGO_TARGET_DIR=/target \
    -e CARGO_BUILD_JOBS="$cpus" -e RAYON_NUM_THREADS="$cpus" \
    -v "$cargo_home/registry:/cargo/registry" -v "$cargo_home/git:/cargo/git" \
    -v "$root:/src" -v "$root/target/docker-dev:/target" -w /src \
    "$image" cargo "$@"
