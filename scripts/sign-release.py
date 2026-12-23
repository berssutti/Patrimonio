#!/usr/bin/env python3
"""Assina artefatos de release do Patrimônio no formato minisign (Fase 8C/8.5).

Sem dependências externas (só a biblioteca padrão): Ed25519 puro (RFC 8032)
para assinar/verificar. A chave privada NUNCA fica no repositório: vem de um
arquivo fora dele (PEM PKCS#8 do OpenSSL ou seed bruto de 32 bytes), via
--private-key-pem/--seed-file ou as variáveis PATRIMONIO_UPDATER_PRIVATE_KEY_PEM
(caminho) / PATRIMONIO_UPDATER_SEED_FILE (caminho). Em CI, o segredo é gravado
pelo workflow em diretório temporário do runner, com permissão 0600, e removido
ao final; este script nunca imprime a chave.

Formato produzido (minisign): arquivo `<artefato>.minisig` com comentário não
confiável, assinatura "Ed" (Ed25519 puro sobre os bytes do artefato) e
comentário confiável com timestamp + assinatura global sobre
(assinatura || comentário). O número da chave (keynum, 8 bytes) é derivado de
forma determinística da chave pública
(sha256("patrimonio-updater-v1" || pubkey)[:8]) quando a chave vem de PEM/seed;
é o mesmo valor embutido na chave pública publicada no repositório, e o
verificador confere a igualdade entre os dois.

Uso:
  sign-release.py assinatura.deb --private-key-pem ~/.config/patrimonio/updater-keys/updater-private.pem
  sign-release.py --print-public-key --private-key-pem CHAVE.pem
  sign-release.py --verify assinatura.deb --public-key-file pubkey.txt
  sign-release.py --emit-manifest latest.json --version 0.11.0 \
      --url https://exemplo.invalid/Patrimonio_0.11.0_amd64.deb assinatura.deb --notes "..."
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import sys
import time
from pathlib import Path

# --- Ed25519 puro (RFC 8032), apenas para o script de release -----------------
_Q = 2**255 - 19
_L = 2**252 + 27742317777372353535851937790883648493


def _inv(x: int) -> int:
    return pow(x, _Q - 2, _Q)


_D = (-121665 * _inv(121666)) % _Q
_I = pow(2, (_Q - 1) // 4, _Q)


def _xrecover(y: int) -> int:
    xx = (y * y - 1) * _inv(_D * y * y + 1) % _Q
    x = pow(xx, (_Q + 3) // 8, _Q)
    if (x * x - xx) % _Q != 0:
        x = (x * _I) % _Q
    if x % 2 != 0:
        x = _Q - x
    return x


_BY = (4 * _inv(5)) % _Q
_BX = _xrecover(_BY)
_B = (_BX, _BY)


def _edwards(p, q):
    x1, y1 = p
    x2, y2 = q
    denom = _inv(1 + _D * x1 * x2 * y1 * y2 % _Q)
    x3 = (x1 * y2 + x2 * y1) * denom % _Q
    denom2 = _inv(1 - _D * x1 * x2 * y1 * y2 % _Q)
    y3 = (y1 * y2 + x1 * x2) * denom2 % _Q
    return x3, y3


def _scalarmult(p, e: int):
    if e == 0:
        return (0, 1)
    q = _scalarmult(p, e // 2)
    q = _edwards(q, q)
    if e & 1:
        q = _edwards(q, p)
    return q


def _encodeint(y: int) -> bytes:
    return y.to_bytes(32, "little")


def _encodepoint(p) -> bytes:
    x, y = p
    bits = y | ((x & 1) << 255)
    return bits.to_bytes(32, "little")


def _decodeint(s: bytes) -> int:
    return int.from_bytes(s, "little")


def _decodepoint(s: bytes):
    if len(s) != 32:
        raise ValueError("ponto inválido")
    bits = int.from_bytes(s, "little")
    y = bits & ((1 << 255) - 1)
    sign = bits >> 255
    if y >= _Q:
        raise ValueError("ponto inválido")
    x = _xrecover(y)
    if (x & 1) != sign:
        x = _Q - x
    if (x * x - (y * y - 1) * _inv(_D * y * y + 1)) % _Q != 0 and x != 0:
        # _xrecover já devolve uma raiz; qualquer inconsistência rejeita.
        if (-x * -x - (y * y - 1) * _inv(_D * y * y + 1)) % _Q != 0:
            raise ValueError("ponto fora da curva")
    return x, y


def _hint(m: bytes) -> int:
    return int.from_bytes(hashlib.sha512(m).digest(), "little")


def ed25519_publickey(seed: bytes) -> bytes:
    if len(seed) != 32:
        raise ValueError("seed Ed25519 deve ter 32 bytes")
    h = hashlib.sha512(seed).digest()
    a = int.from_bytes(h[:32], "little")
    a &= (1 << 254) - 8
    a |= 1 << 254
    return _encodepoint(_scalarmult(_B, a))


def ed25519_sign(seed: bytes, message: bytes) -> bytes:
    if len(seed) != 32:
        raise ValueError("seed Ed25519 deve ter 32 bytes")
    h = hashlib.sha512(seed).digest()
    a = int.from_bytes(h[:32], "little")
    a &= (1 << 254) - 8
    a |= 1 << 254
    prefix = h[32:]
    pub = _encodepoint(_scalarmult(_B, a))
    r = _hint(prefix + message) % _L
    r_enc = _encodepoint(_scalarmult(_B, r))
    s = (r + _hint(r_enc + pub + message) * a) % _L
    return r_enc + _encodeint(s)


def ed25519_verify(pub: bytes, message: bytes, sig: bytes) -> bool:
    if len(pub) != 32 or len(sig) != 64:
        return False
    r_enc, s_enc = sig[:32], sig[32:]
    s = _decodeint(s_enc)
    if s >= _L:
        return False
    try:
        r_point = _decodepoint(r_enc)
        a_point = _decodepoint(pub)
    except ValueError:
        return False
    h = _hint(r_enc + pub + message) % _L
    left = _scalarmult(_B, s)
    right = _edwards(r_point, _scalarmult(a_point, h))
    return left == right


# --- Chaves e formato minisign -------------------------------------------------


def load_seed(pem_path: str | None, seed_path: str | None) -> bytes:
    if seed_path:
        data = Path(seed_path).read_bytes()
        if len(data) != 32:
            raise SystemExit("seed bruto deve ter exatamente 32 bytes")
        return data
    pem = Path(pem_path).read_text(encoding="utf-8")
    body = "".join(
        line.strip()
        for line in pem.splitlines()
        if line.strip() and not line.startswith("-----")
    )
    der = base64.b64decode(body)
    # PKCS#8 Ed25519 (192 bits de cabeçalho fixos): a seed é o último OCTET STRING.
    if len(der) < 32:
        raise SystemExit("chave PEM inválida (curta demais)")
    return der[-32:]


def keynum_from_pub(pub: bytes) -> bytes:
    return hashlib.sha256(b"patrimonio-updater-v1" + pub).digest()[:8]


def minisign_public_key(pub: bytes) -> str:
    blob = b"Ed" + keynum_from_pub(pub) + pub
    return (
        "untrusted comment: Patrimonio updater public key\n"
        + base64.b64encode(blob).decode()
        + "\n"
    )


def minisign_sign(seed: bytes, message: bytes) -> str:
    pub = ed25519_publickey(seed)
    keynum = keynum_from_pub(pub)
    sig = ed25519_sign(seed, message)
    trusted = f"timestamp:{int(time.time())}\tPatrimonio release signature"
    global_sig = ed25519_sign(seed, sig + trusted.encode())
    return (
        "untrusted comment: signature from Patrimonio updater secret key\n"
        + base64.b64encode(b"Ed" + keynum + sig).decode()
        + "\n"
        + f"trusted comment: {trusted}\n"
        + base64.b64encode(b"ED" + global_sig).decode()
        + "\n"
    )


def parse_minisign_public_key(text: str) -> tuple[bytes, bytes]:
    lines = [line.strip() for line in text.strip().splitlines() if line.strip()]
    blob = base64.b64decode(lines[-1])
    if len(blob) != 42 or blob[:2] != b"Ed":
        raise ValueError("chave pública minisign inválida")
    return blob[2:10], blob[10:42]


def parse_minisign_signature(text: str) -> tuple[bytes, bytes, bytes | None, bytes | None]:
    lines = [line.strip() for line in text.strip().splitlines() if line.strip()]
    blob = base64.b64decode(lines[1])
    if len(blob) != 74 or blob[:2] != b"Ed":
        raise ValueError("assinatura minisign inválida")
    trusted = None
    global_sig = None
    if len(lines) >= 4 and lines[2].startswith("trusted comment:"):
        trusted = lines[2].split(":", 1)[1].strip().encode()
        gblob = base64.b64decode(lines[3])
        if len(gblob) == 66 and gblob[:2] == b"ED":
            global_sig = gblob[2:66]
    return blob[2:10], blob[10:74], trusted, global_sig


def verify_minisign(pubkey_text: str, signature_text: str, message: bytes) -> bool:
    keynum, pub = parse_minisign_public_key(pubkey_text)
    sig_keynum, sig, trusted, global_sig = parse_minisign_signature(signature_text)
    if keynum != sig_keynum:
        return False
    if not ed25519_verify(pub, message, sig):
        return False
    if trusted is not None and global_sig is not None:
        if ed25519_verify(pub, sig + trusted, global_sig):
            return True
        full_line = b"trusted comment: " + trusted
        return ed25519_verify(pub, sig + full_line, global_sig)
    return True


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", nargs="?", help="arquivo a assinar/verificar (.deb)")
    parser.add_argument("--private-key-pem", default=os.environ.get("PATRIMONIO_UPDATER_PRIVATE_KEY_PEM"))
    parser.add_argument("--seed-file", default=os.environ.get("PATRIMONIO_UPDATER_SEED_FILE"))
    parser.add_argument("--public-key", help="chave pública minisign (texto) para --verify")
    parser.add_argument("--public-key-file", help="arquivo com a chave pública minisign")
    parser.add_argument("--signature-file", help="arquivo .minisig (padrão: <artefato>.minisig)")
    parser.add_argument("--print-public-key", action="store_true")
    parser.add_argument("--verify", action="store_true")
    parser.add_argument("--emit-manifest", metavar="SAIDA", help="escreve o manifest latest.json")
    parser.add_argument("--version", help="versão do release (para o manifest)")
    parser.add_argument("--url", help="URL publicada do .deb (para o manifest)")
    parser.add_argument("--notes", default="")
    parser.add_argument("--pub-date", default="")
    args = parser.parse_args(argv)

    if args.verify:
        if not args.artifact:
            parser.error("--verify exige o artefato")
        pub_text = args.public_key or Path(args.public_key_file).read_text(encoding="utf-8")
        sig_path = args.signature_file or args.artifact + ".minisig"
        sig_text = Path(sig_path).read_text(encoding="utf-8")
        message = Path(args.artifact).read_bytes()
        ok = verify_minisign(pub_text, sig_text, message)
        print("assinatura válida" if ok else "assinatura INVÁLIDA")
        return 0 if ok else 1

    if not (args.private_key_pem or args.seed_file):
        parser.error("informe --private-key-pem ou --seed-file (chave fora do repositório)")
    seed = load_seed(args.private_key_pem, args.seed_file)

    if args.print_public_key:
        sys.stdout.write(minisign_public_key(ed25519_publickey(seed)))
        return 0

    if not args.artifact:
        parser.error("informe o artefato a assinar")
    message = Path(args.artifact).read_bytes()
    signature = minisign_sign(seed, message)
    sig_path = args.signature_file or args.artifact + ".minisig"
    with open(sig_path, "w", encoding="utf-8") as fh:
        fh.write(signature)
    print(f"assinado: {sig_path}")

    if args.emit_manifest:
        if not args.version or not args.url:
            parser.error("--emit-manifest exige --version e --url")
        manifest = {
            "version": args.version,
            "notes": args.notes,
            "pub_date": args.pub_date or time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "platforms": {
                "linux-x86_64-deb": {"url": args.url, "signature": signature},
                "linux-x86_64": {"url": args.url, "signature": signature},
            },
        }
        with open(args.emit_manifest, "w", encoding="utf-8") as fh:
            json.dump(manifest, fh, indent=2, ensure_ascii=False)
            fh.write("\n")
        print(f"manifest: {args.emit_manifest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
