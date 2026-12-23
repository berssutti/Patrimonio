#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
docker build --tag patrimonio-homologacao:ubuntu24 - < tests/linux/Dockerfile
base=src-tauri/target/release/bundle/deb
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
version=$(node -p "require('./package.json').version")
cp "$base/Patrimonio_0.6.0_amd64.deb" "$tmp/anterior.deb"
cp "$base/Patrimonio_${version}_amd64.deb" "$tmp/candidato.deb"
cp tests/linux/pacotes.sh "$tmp/"
tar -C "$tmp" -cf - anterior.deb candidato.deb pacotes.sh | docker run --rm -i --network none -e "CANDIDATO=$version" patrimonio-homologacao:ubuntu24 bash -ec 'cd /tmp; tar -xf -; bash pacotes.sh'
