"""Confere as versões do desktop e a tag de publicação (Python 3.11+)."""

import json
import os
import re
import tomllib
from pathlib import Path

package = json.loads(Path("package.json").read_text())
lock = json.loads(Path("package-lock.json").read_text())
tauri = json.loads(Path("src-tauri/tauri.conf.json").read_text())
cargo = tomllib.loads(Path("src-tauri/Cargo.toml").read_text())["package"]
crates = tomllib.loads(Path("src-tauri/Cargo.lock").read_text())["package"]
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
}
for source, actual in versions.items():
    if actual != version:
        raise SystemExit(f"{source}: esperado {version}, encontrado {actual}")

if os.getenv("GITHUB_REF_TYPE") == "tag" and os.getenv("GITHUB_REF_NAME") != f"v{version}":
    raise SystemExit(f"A tag deve ser v{version}")
print(f"Versão conferida: {version}")
