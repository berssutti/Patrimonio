"""Gateway Open Finance do Patrimônio (MVP05).

Expõe o contrato HTTP descrito em ``services/open-finance-gateway/README.md`` e mantém as credenciais
da Pluggy somente no servidor. A página hospedada em ``/connect/{id}``
carrega o Pluggy Connect Widget e conclui a sessão chamando o endpoint de
complete com o ``itemId`` devolvido pelo widget.
"""

from __future__ import annotations

import html
import json
import secrets
import uuid
from datetime import timedelta

from fastapi import Depends, FastAPI, Request
from fastapi.exceptions import RequestValidationError
from fastapi.responses import HTMLResponse, JSONResponse
from pydantic import BaseModel
from starlette.exceptions import HTTPException as StarletteHTTPException

from .errors import GatewayError, PluggyError, gateway_error_from_pluggy
from .normalize import normalize_connector
from .pluggy import PluggyClient, connect_token_expiry
from .settings import Settings
from .snapshot import build_snapshot
from .store import Store, iso_z, now_iso, parse_iso, utcnow

_PERMISSION_TO_PRODUCT = {
    "accounts": "ACCOUNTS",
    "transactions": "TRANSACTIONS",
    "cards": "CREDIT_CARDS",
    "loans": "LOANS",
    "investments": "INVESTMENTS",
}

_RECONNECT_REASONS = {
    "not_found": "item_not_found",
    "consent_expired": "consent_expired",
    "consent_revoked": "consent_revoked",
    "auth": "login_error",
}

_CONNECT_PAGE_TEMPLATE = """<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Autorizar conexão — Patrimônio</title>
<style>
body { font-family: system-ui, sans-serif; margin: 2rem auto; max-width: 36rem; padding: 0 1rem; }
button { padding: 0.6rem 1.1rem; font-size: 1rem; cursor: pointer; }
#status { margin-top: 1rem; }
</style>
<script src="https://cdn.pluggy.ai/pluggy-connect/v2.5.0/pluggy-connect.js"></script>
</head>
<body>
<main>
<h1>Conectar conta</h1>
<p>Você autorizará o acesso aos dados da instituição <strong>__INSTITUTION__</strong> por meio da Pluggy. Conclua o fluxo no widget e volte ao Patrimônio.</p>
<button id="connect-btn" type="button">Autorizar instituição</button>
<p id="status" role="status">Abrindo o assistente de conexão…</p>
</main>
<script>
(function () {
  var connectToken = __CONNECT_TOKEN_JSON__;
  var sessionId = __SESSION_ID_JSON__;
  var includeSandbox = __INCLUDE_SANDBOX_JSON__;
  var statusEl = document.getElementById('status');
  function show(message) { statusEl.textContent = message; }
  if (typeof PluggyConnect === 'undefined') {
    show('Não foi possível carregar o assistente de conexão. Verifique sua conexão com a internet e recarregue a página.');
    return;
  }
  var widget = new PluggyConnect({
    connectToken: connectToken,
    includeSandbox: includeSandbox,
    onSuccess: function (data) {
      var itemId = data && data.item && data.item.id ? data.item.id : (data && (data.id || data.itemId));
      if (!itemId) { show('Conexão recebida sem identificador. Volte ao Patrimônio e tente novamente.'); return; }
      show('Autorização concluída. Confirmando no Patrimônio…');
      fetch('/v1/connect-sessions/' + encodeURIComponent(sessionId) + '/complete', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ itemId: itemId })
      }).then(function (response) {
        return response.json().catch(function () { return {}; }).then(function (payload) {
          if (response.ok && payload && payload.ok) {
            show('Conexão autorizada com sucesso. Você já pode voltar ao Patrimônio e sincronizar.');
            if (widget.close) { widget.close(); }
          } else {
            show('A autorização foi concluída na instituição, mas o Patrimônio não conseguiu confirmá-la. Volte ao aplicativo e verifique o status da conexão.');
          }
        });
      }).catch(function () {
        show('A autorização foi concluída na instituição, mas o Patrimônio não conseguiu confirmá-la. Volte ao aplicativo e verifique o status da conexão.');
      });
    },
    onError: function () {
      show('A conexão não foi concluída. Volte ao Patrimônio para tentar novamente ou reconectar.');
    },
    onClose: function () {
      show('Assistente fechado. Se a autorização não foi concluída, volte ao Patrimônio para tentar novamente.');
    }
  });
  document.getElementById('connect-btn').addEventListener('click', function () {
    if (widget.show) { widget.show(); } else { widget.init(); }
  });
  widget.init();
})();
</script>
</body>
</html>
"""

_MESSAGE_PAGE_TEMPLATE = """<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>__TITLE__ — Patrimônio</title>
<style>body { font-family: system-ui, sans-serif; margin: 2rem auto; max-width: 36rem; padding: 0 1rem; }</style>
</head>
<body><main><h1>__TITLE__</h1><p>__MESSAGE__</p></main></body>
</html>
"""


def _safe_json(value: object) -> str:
    return json.dumps(value).replace("</", "<\\/")


# Fase 8B (8.4): os corpos aceitos pelo gateway são JSON pequenos
# (criar conexão, completar sessão); acima disso a requisição é
# recusada antes de tocar as rotas.
_MAX_REQUEST_BYTES = 64 * 1024

_CONNECT_CSP = (
    "default-src 'none'; script-src 'self' https://cdn.pluggy.ai 'unsafe-inline'; "
    "style-src 'unsafe-inline'; img-src 'self' data:; "
    "connect-src 'self' https://*.pluggy.ai wss://*.pluggy.ai; "
    "frame-src https://*.pluggy.ai https://cdn.pluggy.ai; frame-ancestors 'none'"
)
_API_CSP = "default-src 'none'; frame-ancestors 'none'"


class _GatewayMiddleware:
    """ASGI middleware: headers de segurança e redação de IDs em logs.

    O ``session_id`` de ``/connect/...`` e de ``/v1/connect-sessions/...``
    funciona como credencial de curta duração; ele é removido do ``scope``
    ao final da requisição para não vazar nos logs de acesso do servidor.
    """

    def __init__(self, app) -> None:  # noqa: ANN001
        self.app = app

    async def __call__(self, scope, receive, send):  # noqa: ANN001
        if scope.get("type") != "http":
            await self.app(scope, receive, send)
            return

        # Limite de payload declarado (Content-Length) para escritas.
        method = str(scope.get("method") or "").upper()
        if method in ("POST", "PUT", "PATCH", "DELETE"):
            for name, value in scope.get("headers", []):
                if name.lower() == b"content-length":
                    try:
                        declared = int(value.decode("latin-1"))
                    except (ValueError, UnicodeDecodeError):
                        declared = 0
                    if declared > _MAX_REQUEST_BYTES:
                        body = json.dumps(
                            {
                                "error": {
                                    "kind": "invalid_response",
                                    "code": "PAYLOAD_TOO_LARGE",
                                    "message": "O corpo da requisição excede o limite de 64 KiB.",
                                }
                            }
                        ).encode("utf-8")
                        await send(
                            {
                                "type": "http.response.start",
                                "status": 413,
                                "headers": [
                                    (b"content-type", b"application/json"),
                                    (b"content-length", str(len(body)).encode()),
                                ],
                            }
                        )
                        await send({"type": "http.response.body", "body": body})
                        return
                    break

        is_connect_page = str(scope.get("path") or "").startswith("/connect/")

        async def send_wrapper(message) -> None:  # noqa: ANN001
            if message.get("type") == "http.response.start":
                headers = [
                    (name, value)
                    for name, value in message.get("headers", [])
                    if name.lower()
                    not in (
                        b"cache-control",
                        b"x-content-type-options",
                        b"referrer-policy",
                        b"content-security-policy",
                        b"x-frame-options",
                    )
                ]
                headers.append((b"cache-control", b"no-store"))
                headers.append((b"x-content-type-options", b"nosniff"))
                headers.append((b"referrer-policy", b"no-referrer"))
                headers.append((b"x-frame-options", b"DENY"))
                csp = _CONNECT_CSP if is_connect_page else _API_CSP
                headers.append((b"content-security-policy", csp.encode("latin-1")))
                message = {**message, "headers": headers}
            await send(message)

        try:
            await self.app(scope, receive, send_wrapper)
        finally:
            path = scope.get("path") or ""
            parts = path.split("/")
            redacted = None
            if len(parts) > 2 and parts[1] == "connect" and parts[2]:
                redacted = "/connect/<redacted>"
            elif (
                len(parts) > 4
                and parts[1] == "v1"
                and parts[2] == "connect-sessions"
                and parts[3]
            ):
                redacted = "/v1/connect-sessions/<redacted>/" + "/".join(parts[4:])
            if redacted is not None:
                scope["path"] = redacted
                scope["raw_path"] = redacted.encode("latin-1")


class CreateConnectionRequest(BaseModel):
    institutionId: str | int
    permissions: list[str]


class CompleteRequest(BaseModel):
    itemId: str


def create_app(
    settings: Settings | None = None,
    pluggy_client: PluggyClient | None = None,
    store: Store | None = None,
) -> FastAPI:
    resolved_settings = settings or Settings.from_env()
    pluggy = pluggy_client or PluggyClient(resolved_settings)
    resolved_store = store or Store(resolved_settings.database_path)

    app = FastAPI(title="Patrimônio Open Finance Gateway")
    app.state.settings = resolved_settings
    app.state.pluggy = pluggy
    app.state.store = resolved_store
    app.add_middleware(_GatewayMiddleware)

    # -- erros -----------------------------------------------------------

    def error_response(error: GatewayError) -> JSONResponse:
        return JSONResponse(status_code=error.http_status, content=error.to_payload())

    @app.exception_handler(GatewayError)
    async def gateway_error_handler(_request: Request, exc: GatewayError) -> JSONResponse:
        return error_response(exc)

    @app.exception_handler(PluggyError)
    async def pluggy_error_handler(_request: Request, exc: PluggyError) -> JSONResponse:
        return error_response(gateway_error_from_pluggy(exc))

    @app.exception_handler(RequestValidationError)
    async def validation_handler(_request: Request, _exc: RequestValidationError) -> JSONResponse:
        return error_response(
            GatewayError("INVALID_REQUEST", "Dados da requisição inválidos.", "other", 400)
        )

    @app.exception_handler(StarletteHTTPException)
    async def http_handler(_request: Request, exc: StarletteHTTPException) -> JSONResponse:
        if exc.status_code == 404:
            return error_response(GatewayError("NOT_FOUND", "Recurso não encontrado.", "not_found", 404))
        return error_response(
            GatewayError("INVALID_REQUEST", "Dados da requisição inválidos.", "other", exc.status_code)
        )

    @app.exception_handler(Exception)
    async def unexpected_handler(_request: Request, _exc: Exception) -> JSONResponse:
        return error_response(
            GatewayError("INTERNAL_ERROR", "Erro interno do gateway.", "other", 500)
        )

    # -- autenticação do gateway ------------------------------------------

    async def require_gateway_token(request: Request) -> None:
        expected = resolved_settings.gateway_token
        if not expected:
            return
        header = request.headers.get("authorization") or ""
        scheme, _, provided = header.partition(" ")
        if scheme.lower() != "bearer" or not provided or not secrets.compare_digest(
            provided.strip(), expected
        ):
            raise GatewayError(
                "GATEWAY_UNAUTHORIZED",
                "Token de acesso ao gateway inválido.",
                "auth",
                401,
            )

    bearer = [Depends(require_gateway_token)]

    # -- helpers ------------------------------------------------------------

    def authorization_url(session_id: str) -> str:
        return f"{resolved_settings.public_base_url}/connect/{session_id}"

    def products_for_permissions(permissions: list[str]) -> list[str]:
        requested = set(permissions)
        if requested.intersection(("transactions", "cards", "loans")):
            requested.add("accounts")
        return [
            product for permission, product in _PERMISSION_TO_PRODUCT.items()
            if permission in requested
        ]

    def validated_permissions(raw: object) -> list[str]:
        if not isinstance(raw, list) or not raw:
            raise GatewayError(
                "INVALID_PERMISSIONS",
                "Informe ao menos uma permissão válida.",
                "other",
                400,
            )
        permissions: list[str] = []
        for item in raw:
            if not isinstance(item, str) or item not in _PERMISSION_TO_PRODUCT:
                raise GatewayError(
                    "INVALID_PERMISSIONS",
                    "Permissão inválida.",
                    "other",
                    400,
                )
            if item not in permissions:
                permissions.append(item)
        return permissions

    def get_connection_or_404(connection_id: str) -> dict:
        connection = resolved_store.get_connection(connection_id)
        if connection is None:
            raise GatewayError("CONNECTION_NOT_FOUND", "Conexão não encontrada.", "not_found", 404)
        return connection

    def mark_reconnect_required(connection: dict, reason: str) -> dict:
        updated = resolved_store.update_connection(
            connection["id"], status="reconnect_required", reason=reason
        )
        return updated or connection

    def latest_usable_session(connection_id: str) -> dict | None:
        session = resolved_store.latest_pending_session(connection_id)
        if session is None:
            return None
        expires_at = parse_iso(session.get("expires_at"))
        if expires_at is not None and expires_at <= utcnow():
            resolved_store.update_session(
                session["id"], status="expired", connect_token=None
            )
            return None
        return session

    def mint_session_record(
        connection: dict,
        connector_id: str,
        mode: str,
        expected_item_id: str | None,
    ) -> dict:
        """Cria o connect token na Pluggy e devolve o registro da sessão."""
        session_id = str(uuid.uuid4())
        redirect_uri = authorization_url(session_id)
        token = pluggy.create_connect_token(
            item_id=expected_item_id,
            products=products_for_permissions(connection["permissions"]),
            client_user_id=connection["id"],
            oauth_redirect_uri=redirect_uri,
        )
        fallback_expiry = utcnow() + timedelta(
            minutes=resolved_settings.connect_session_ttl_minutes
        )
        expires_at = connect_token_expiry(token, fallback_expiry)
        return {
            "id": session_id,
            "connection_id": connection["id"],
            "mode": mode,
            "connector_id": str(connector_id),
            "expected_item_id": expected_item_id,
            "connect_token": token,
            "status": "pending",
            "expires_at": iso_z(expires_at),
            "completed_at": None,
            "completed_item_id": None,
        }

    def item_refresh_updates(connection: dict, item: dict) -> dict:
        status = str(item.get("status") or "").strip().upper()
        execution = str(item.get("executionStatus") or "").strip().upper()
        consent_expires = item.get("consentExpiresAt")
        updates: dict = {}
        if isinstance(consent_expires, str) and consent_expires:
            updates["expires_at"] = consent_expires
        connector = item.get("connector")
        if isinstance(connector, dict) and connector.get("name"):
            updates["institution_name"] = str(connector["name"])
        expires_dt = parse_iso(consent_expires)
        consent_expired_now = (
            expires_dt is not None
            and expires_dt <= utcnow()
            and status in ("UPDATED", "LOGIN_ERROR", "OUTDATED")
        )
        current_status = connection["status"]
        if execution == "USER_AUTHORIZATION_EXPIRED" or consent_expired_now:
            updates.update(status="reconnect_required", reason="consent_expired")
        elif execution == "USER_AUTHORIZATION_REVOKED":
            updates.update(status="reconnect_required", reason="consent_revoked")
        elif status == "LOGIN_ERROR" or (
            status == "OUTDATED"
            and execution in ("INVALID_CREDENTIALS_MFA", "USER_INPUT_TIMEOUT", "ACCOUNT_NEEDS_ACTION")
        ):
            updates.update(status="reconnect_required", reason="login_error")
        elif status == "UPDATED":
            updates.update(status="active", reason=None)
        elif status in ("WAITING_USER_INPUT", "WAITING_USER_ACTION"):
            updates.update(status=current_status, reason=status.lower())
        elif status in ("UPDATING", "OUTDATED"):
            updates.update(
                status=current_status,
                reason=None if current_status == "active" else connection.get("reason"),
            )
        return updates

    def apply_item_refresh(connection: dict, item: dict) -> dict:
        updates = item_refresh_updates(connection, item)
        if updates:
            refreshed = resolved_store.update_connection(connection["id"], **updates)
            if refreshed is not None:
                return refreshed
        return connection

    def public_connection_view(connection: dict) -> dict:
        url = None
        if connection["status"] == "pending_authorization":
            session = latest_usable_session(connection["id"])
            if session is not None:
                url = authorization_url(session["id"])
        return {
            "id": connection["id"],
            "status": connection["status"],
            "authorizationUrl": url,
            "expiresAt": connection.get("expires_at"),
            "reason": connection.get("reason"),
        }

    def refresh_connection_from_item(connection: dict) -> dict:
        item_id = connection.get("provider_item_id")
        if not item_id:
            return connection
        try:
            item = pluggy.get_item(item_id)
        except PluggyError as exc:
            reason = _RECONNECT_REASONS.get(exc.kind)
            if reason:
                return mark_reconnect_required(connection, reason)
            return connection
        return apply_item_refresh(connection, item)

    # -- rotas --------------------------------------------------------------

    @app.get("/health")
    async def health() -> dict:
        return {"ok": True}

    @app.get("/v1/institutions", dependencies=bearer)
    async def institutions() -> dict:
        connectors = pluggy.list_connectors()
        result = []
        for connector in connectors or []:
            if isinstance(connector, dict) and connector.get("id") is not None:
                result.append(normalize_connector(connector))
        return {"institutions": result}

    @app.post("/v1/connections", dependencies=bearer)
    async def create_connection(body: CreateConnectionRequest) -> dict:
        institution_id = str(body.institutionId).strip()
        if not institution_id:
            raise GatewayError(
                "INVALID_INSTITUTION", "Instituição inválida.", "other", 400
            )
        permissions = validated_permissions(body.permissions)
        connector = pluggy.get_connector(institution_id)
        connection_id = str(uuid.uuid4())
        connection = {
            "id": connection_id,
            "institution_id": institution_id,
            "institution_name": _connector_name(connector, institution_id),
            "institution_is_sandbox": bool(connector.get("isSandbox")),
            "provider_item_id": None,
            "status": "pending_authorization",
            "permissions": permissions,
            "reason": None,
            "expires_at": None,
        }
        # Token primeiro: se a Pluggy falhar, nada é persistido.
        session = mint_session_record(connection, institution_id, "create", None)
        resolved_store.create_connection(connection)
        resolved_store.create_session(session)
        return {
            "id": connection_id,
            "status": "pending_authorization",
            "authorizationUrl": authorization_url(session["id"]),
        }

    @app.get("/v1/connections/{connection_id}", dependencies=bearer)
    async def connection_status(connection_id: str) -> dict:
        connection = get_connection_or_404(connection_id)
        if connection["status"] in ("active", "reconnect_required"):
            connection = refresh_connection_from_item(connection)
        return public_connection_view(connection)

    @app.post("/v1/connections/{connection_id}/reconnect", dependencies=bearer)
    async def reconnect(connection_id: str) -> dict:
        connection = get_connection_or_404(connection_id)
        existing_item_id = connection.get("provider_item_id")
        # Com item válido faz update; revogada ou sem item vira uma nova
        # autorização (novo item na Pluggy) vinculada ao mesmo id local.
        use_existing_item = bool(existing_item_id) and connection["status"] != "revoked"
        mode = "reconnect" if use_existing_item else "create"
        expected_item_id = existing_item_id if use_existing_item else None
        record = mint_session_record(
            connection,
            connection["institution_id"],
            mode,
            expected_item_id,
        )
        # A nova sessão substitui qualquer pendente anterior (token apagado).
        resolved_store.cancel_pending_sessions(connection["id"])
        session = resolved_store.create_session(record)
        updates: dict = {"status": "pending_authorization", "reason": "reconnect"}
        if not use_existing_item:
            updates["provider_item_id"] = None
            updates["expires_at"] = None
        resolved_store.update_connection(connection["id"], **updates)
        return {
            "id": connection["id"],
            "status": "pending_authorization",
            "authorizationUrl": authorization_url(session["id"]),
        }

    @app.delete("/v1/connections/{connection_id}", dependencies=bearer)
    async def revoke(connection_id: str) -> dict:
        connection = get_connection_or_404(connection_id)
        if connection["status"] == "revoked":
            return {"ok": True}
        item_id = connection.get("provider_item_id")
        if item_id:
            try:
                pluggy.delete_item(item_id)
            except PluggyError as exc:
                if exc.kind != "not_found":
                    raise
        resolved_store.cancel_pending_sessions(connection["id"])
        resolved_store.update_connection(
            connection["id"], status="revoked", reason="revoked"
        )
        return {"ok": True}

    @app.post("/v1/connections/{connection_id}/sync", dependencies=bearer)
    async def sync(connection_id: str) -> dict:
        connection = get_connection_or_404(connection_id)
        if connection["status"] == "revoked":
            raise GatewayError(
                "CONNECTION_REVOKED",
                "Esta conexão foi revogada.",
                "consent_revoked",
                403,
            )
        if connection["status"] == "pending_authorization":
            raise GatewayError(
                "CONNECTION_NOT_ACTIVE",
                "A autorização ainda está pendente.",
                "other",
                409,
            )
        if connection["status"] == "reconnect_required":
            raise _reconnect_error(connection.get("reason"))
        if not connection.get("provider_item_id"):
            raise GatewayError(
                "CONNECTION_NOT_ACTIVE",
                "Conexão sem item autorizado.",
                "other",
                409,
            )
        item_id = str(connection["provider_item_id"])
        connection = apply_item_refresh(connection, pluggy.get_item(item_id))
        if connection["status"] != "active":
            raise _reconnect_error(connection.get("reason"))

        try:
            accounts = pluggy.list_accounts(item_id)
        except PluggyError as exc:
            reason = _RECONNECT_REASONS.get(exc.kind)
            if reason:
                mark_reconnect_required(connection, reason)
            raise
        return build_snapshot(pluggy, connection, accounts, resolved_settings.sync_window_days)

    # -- página hospedada e complete -----------------------------------------

    def message_page(title: str, message: str, status_code: int = 200) -> HTMLResponse:
        content = _MESSAGE_PAGE_TEMPLATE.replace("__TITLE__", html.escape(title)).replace(
            "__MESSAGE__", html.escape(message)
        )
        return HTMLResponse(content=content, status_code=status_code)

    @app.get("/connect/{session_id}")
    async def connect_page(session_id: str) -> HTMLResponse:
        session = resolved_store.get_session(session_id)
        if session is None:
            return message_page(
                "Página não encontrada",
                "Este link de autorização não é válido. Volte ao Patrimônio e tente novamente.",
                404,
            )
        connection = resolved_store.get_connection(session["connection_id"])
        if connection is not None and connection["status"] == "revoked":
            resolved_store.update_session(
                session["id"], status="cancelled", connect_token=None
            )
            return message_page(
                "Conexão revogada",
                "Esta conexão foi revogada no Patrimônio. Volte ao aplicativo e use Reconectar para autorizar novamente.",
            )
        if session["status"] == "completed":
            return message_page(
                "Autorização já concluída",
                "Esta autorização já foi concluída. Você já pode voltar ao Patrimônio.",
            )
        if session["status"] == "failed":
            return message_page(
                "Autorização não concluída",
                "A autorização não foi concluída. Volte ao Patrimônio e use a opção de reconectar.",
            )
        expires_at = parse_iso(session.get("expires_at"))
        if session["status"] != "pending" or (
            expires_at is not None and expires_at <= utcnow()
        ):
            if session["status"] == "pending":
                resolved_store.update_session(
                    session["id"], status="expired", connect_token=None
                )
            return message_page(
                "Autorização expirada",
                "Este link de autorização expirou. Volte ao Patrimônio e tente reconectar.",
            )
        token = session.get("connect_token")
        if not token:
            return message_page(
                "Autorização expirada",
                "Este link de autorização expirou. Volte ao Patrimônio e tente reconectar.",
            )
        institution_name = (
            (connection or {}).get("institution_name") or "instituição financeira"
        )
        include_sandbox = bool((connection or {}).get("institution_is_sandbox"))
        content = (
            _CONNECT_PAGE_TEMPLATE.replace(
                "__INSTITUTION__", html.escape(str(institution_name))
            )
            .replace("__CONNECT_TOKEN_JSON__", _safe_json(token))
            .replace("__SESSION_ID_JSON__", _safe_json(session["id"]))
            .replace("__INCLUDE_SANDBOX_JSON__", _safe_json(include_sandbox))
        )
        return HTMLResponse(content=content)

    @app.post("/v1/connect-sessions/{session_id}/complete")
    async def complete_session(session_id: str, body: CompleteRequest) -> dict:
        session = resolved_store.get_session(session_id)
        if session is None:
            raise GatewayError("CONNECT_SESSION_NOT_FOUND", "Sessão não encontrada.", "not_found", 404)
        if session["status"] == "completed":
            raise GatewayError(
                "CONNECT_SESSION_ALREADY_COMPLETED",
                "Esta sessão de autorização já foi concluída.",
                "other",
                409,
            )
        connection = resolved_store.get_connection(session["connection_id"])
        if connection is None:
            raise GatewayError("CONNECTION_NOT_FOUND", "Conexão não encontrada.", "not_found", 404)
        if connection["status"] == "revoked":
            resolved_store.update_session(
                session["id"], status="cancelled", connect_token=None
            )
            raise GatewayError(
                "CONNECTION_REVOKED",
                "Esta conexão foi revogada.",
                "consent_revoked",
                403,
            )
        expires_at = parse_iso(session.get("expires_at"))
        if session["status"] != "pending" or (
            expires_at is not None and expires_at <= utcnow()
        ):
            if session["status"] == "pending":
                resolved_store.update_session(
                    session["id"], status="expired", connect_token=None
                )
            raise GatewayError(
                "CONNECT_SESSION_EXPIRED",
                "A sessão de autorização expirou. Reconecte a partir do Patrimônio.",
                "consent_expired",
                403,
            )
        item_id = str(body.itemId).strip()
        if not item_id:
            raise GatewayError("INVALID_ITEM", "Identificador do item inválido.", "other", 400)

        item = pluggy.get_item(item_id)
        connector = item.get("connector") if isinstance(item, dict) else None
        item_connector_id = connector.get("id") if isinstance(connector, dict) else None
        if item_connector_id is not None and str(item_connector_id) != str(
            session["connector_id"]
        ):
            raise GatewayError(
                "ITEM_CONNECTOR_MISMATCH",
                "O item autorizado pertence a outra instituição.",
                "other",
                400,
            )
        if session.get("expected_item_id") and str(session["expected_item_id"]) != item_id:
            raise GatewayError(
                "ITEM_MISMATCH",
                "O item autorizado não corresponde a esta sessão.",
                "other",
                400,
            )

        status = str(item.get("status") or "").strip().upper()
        execution = str(item.get("executionStatus") or "").strip().upper()
        valid_statuses = {
            "UPDATED",
            "UPDATING",
            "WAITING_USER_INPUT",
            "WAITING_USER_ACTION",
        }
        if status not in valid_statuses:
            kind, reason, code = _item_failure_classification(status, execution)
            if kind == "transient":
                # Item ainda não settled (ex.: OUTDATED genérico): a sessão
                # permanece pendente para nova tentativa de confirmação.
                raise gateway_error_from_pluggy(PluggyError(kind, code))
            resolved_store.update_session(
                session["id"], status="failed", connect_token=None
            )
            mark_reconnect_required(connection, reason)
            raise gateway_error_from_pluggy(PluggyError(kind, code))

        waiting_reason = (
            "waiting_user_input"
            if status == "WAITING_USER_INPUT"
            else "waiting_user_action"
            if status == "WAITING_USER_ACTION"
            else None
        )
        consent_expires = item.get("consentExpiresAt")
        stored_updates: dict = {
            "provider_item_id": item_id,
            "status": "active",
            "reason": waiting_reason,
        }
        if isinstance(consent_expires, str) and consent_expires:
            stored_updates["expires_at"] = consent_expires
        if isinstance(connector, dict) and connector.get("name"):
            stored_updates["institution_name"] = str(connector["name"])
        resolved_store.update_connection(connection["id"], **stored_updates)
        resolved_store.update_session(
            session["id"],
            status="completed",
            connect_token=None,
            completed_at=now_iso(),
            completed_item_id=item_id,
        )
        return {"ok": True, "connectionId": connection["id"], "status": "active"}

    return app


def _connector_name(connector: dict, fallback: str) -> str:
    name = connector.get("name") if isinstance(connector, dict) else None
    return str(name) if name else fallback


def _reconnect_error(reason: str | None) -> GatewayError:
    if reason in ("consent_expired", "consent_revoked"):
        return gateway_error_from_pluggy(PluggyError(reason, reason.upper()))
    return gateway_error_from_pluggy(PluggyError("auth", "PROVIDER_AUTH_FAILED"))


def _item_failure_classification(status: str, execution: str) -> tuple[str, str, str]:
    if execution == "USER_AUTHORIZATION_EXPIRED":
        return "consent_expired", "consent_expired", "CONSENT_EXPIRED"
    if execution == "USER_AUTHORIZATION_REVOKED":
        return "consent_revoked", "consent_revoked", "CONSENT_REVOKED"
    if status == "LOGIN_ERROR":
        return "auth", "login_error", "PROVIDER_LOGIN_ERROR"
    if execution in (
        "INVALID_CREDENTIALS_MFA",
        "USER_INPUT_TIMEOUT",
        "ACCOUNT_NEEDS_ACTION",
    ):
        return "auth", "login_error", "PROVIDER_LOGIN_ERROR"
    return "transient", "login_error", "PLUGGY_ITEM_OUTDATED"


app = create_app()


if __name__ == "__main__":
    import uvicorn

    uvicorn.run(app, host="127.0.0.1", port=8787)
