"""Confere as versões do desktop e a tag de publicação (Python 3.11+)."""

import argparse
import json
import os
import re
import tomllib
from pathlib import Path


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", help="Tag esperada no formato vX.Y.Z")
    args = parser.parse_args()

    package = json.loads(Path("package.json").read_text())
    lock = json.loads(Path("package-lock.json").read_text())
    tauri = json.loads(Path("src-tauri/tauri.conf.json").read_text())
    cargo = tomllib.loads(Path("src-tauri/Cargo.toml").read_text())["package"]
    crates = tomllib.loads(Path("src-tauri/Cargo.lock").read_text())["package"]
    release_manifest = json.loads(Path(".release-please-manifest.json").read_text())
    version = package["version"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise SystemExit(f"Versão inválida em package.json: {version}")

    versions = {
        "package-lock.json": lock["version"],
        "package-lock.json (raiz)": lock["packages"][""]["version"],
        "tauri.conf.json": tauri["version"],
        "Cargo.toml": cargo["version"],
        "Cargo.lock": next(
            (p["version"] for p in crates if p["name"] == cargo["name"] and "source" not in p),
            None,
        ),
        ".release-please-manifest.json": release_manifest.get("."),
    }
    for source, actual in versions.items():
        if actual != version:
            raise SystemExit(f"{source}: esperado {version}, encontrado {actual}")

    expected = args.tag
    if expected is None and os.getenv("GITHUB_REF_TYPE") == "tag":
        expected = os.getenv("GITHUB_REF_NAME")
    if expected is not None and expected != f"v{version}":
        raise SystemExit(f"A tag deve ser v{version}, encontrada {expected}")

    print(f"Versão conferida: {version}")


if __name__ == "__main__":
    main()
