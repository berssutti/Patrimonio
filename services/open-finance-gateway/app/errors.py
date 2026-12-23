"""Erros tipados do gateway.

O envelope público é ``{"error": {"code", "message", "kind"}}``. Mensagens
vindas do provedor nunca são repassadas ao cliente: apenas ``kind`` é usado
para selecionar uma mensagem genérica e segura.
"""

from __future__ import annotations

KIND_HTTP_STATUS: dict[str, int] = {
    "auth": 401,
    "consent_expired": 403,
    "consent_revoked": 403,
    "transient": 502,
    "rate_limit": 429,
    "configuration": 500,
    "invalid_response": 502,
    "not_found": 404,
    "other": 400,
}

KIND_MESSAGES: dict[str, str] = {
    "auth": "Falha de autenticação com o provedor. Reconecte a instituição.",
    "consent_expired": "O consentimento expirou. Reconecte a instituição para continuar.",
    "consent_revoked": "O consentimento foi revogado. Reconecte a instituição para continuar.",
    "transient": "O provedor está temporariamente indisponível. Tente novamente em instantes.",
    "rate_limit": "Limite de requisições do provedor excedido. Tente novamente em instantes.",
    "configuration": "O gateway não está configurado com as credenciais do provedor.",
    "invalid_response": "O provedor retornou uma resposta inválida.",
    "not_found": "Recurso não encontrado.",
    "other": "Requisição inválida.",
}

KIND_DEFAULT_CODES: dict[str, str] = {
    "auth": "PROVIDER_AUTH_FAILED",
    "consent_expired": "CONSENT_EXPIRED",
    "consent_revoked": "CONSENT_REVOKED",
    "transient": "PROVIDER_UNAVAILABLE",
    "rate_limit": "PROVIDER_RATE_LIMITED",
    "configuration": "GATEWAY_NOT_CONFIGURED",
    "invalid_response": "PROVIDER_INVALID_RESPONSE",
    "not_found": "NOT_FOUND",
    "other": "INVALID_REQUEST",
}


class GatewayError(Exception):
    """Erro já no formato público do contrato do gateway."""

    def __init__(
        self,
        code: str,
        message: str,
        kind: str = "other",
        status: int | None = None,
    ) -> None:
        super().__init__(message)
        self.code = code
        self.message = message
        self.kind = kind if kind in KIND_HTTP_STATUS else "other"
        self.http_status = status or KIND_HTTP_STATUS[self.kind]

    def to_payload(self) -> dict:
        return {
            "error": {
                "code": self.code,
                "message": self.message,
                "kind": self.kind,
            }
        }


class PluggyError(Exception):
    """Erro classificado de uma chamada à Pluggy (nunca contém segredos)."""

    def __init__(
        self,
        kind: str,
        code: str,
        http_status: int | None = None,
        code_description: str | None = None,
    ) -> None:
        super().__init__(code)
        self.kind = kind if kind in KIND_HTTP_STATUS else "other"
        self.code = code
        self.http_status = http_status
        self.code_description = code_description


def gateway_error_from_pluggy(error: PluggyError) -> GatewayError:
    kind = error.kind
    return GatewayError(
        code=error.code or KIND_DEFAULT_CODES[kind],
        message=KIND_MESSAGES[kind],
        kind=kind,
    )
