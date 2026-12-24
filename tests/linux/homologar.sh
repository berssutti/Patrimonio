#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
base=src-tauri/target/release/bundle/deb
version=$(node -p "require('./package.json').version")
candidato="${PATRIMONIO_CANDIDATO_DEB:-$base/Patrimonio_${version}_amd64.deb}"
if [ -n "${PATRIMONIO_ANTERIOR_DEB:-}" ]; then
  anterior="$PATRIMONIO_ANTERIOR_DEB"
else
  anterior="tests/linux/fixtures/Patrimonio_0.6.0_amd64.deb"
  (cd tests/linux/fixtures && sha256sum -c --quiet SHA256SUMS)
fi
test -f "$candidato" || { echo "Pacote candidato ausente: $candidato" >&2; exit 1; }
test -f "$anterior" || { echo "Pacote anterior ausente: $anterior" >&2; exit 1; }
test "$(dpkg-deb -f "$candidato" Version)" = "$version"
test "$(dpkg-deb -f "$anterior" Version)" = "0.6.0"
docker build --tag patrimonio-homologacao:ubuntu24 - < tests/linux/Dockerfile
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "$anterior" "$tmp/anterior.deb"
cp "$candidato" "$tmp/candidato.deb"
cp tests/linux/pacotes.sh "$tmp/"
tar -C "$tmp" -cf - anterior.deb candidato.deb pacotes.sh | docker run --rm -i --network none -e "CANDIDATO=$version" patrimonio-homologacao:ubuntu24 bash -ec 'cd /tmp; tar -xf -; bash pacotes.sh'
