"""Cliente HTTP da API Pluggy v2.

Autenticação: ``POST /auth`` com clientId/clientSecret troca por uma API key
(validade ~2h) mantida apenas em memória, renovada com margem antes de
expirar e uma vez em caso de 401/403. Segredos e tokens nunca são logados.
O cliente não segue redirecionamentos e tem timeouts e limites de paginação.
"""

from __future__ import annotations

import base64
import json
import re
import threading
from datetime import datetime, timedelta, timezone
from urllib.parse import parse_qs, quote, urlparse

import httpx

from .errors import PluggyError
from .settings import Settings
from .store import utcnow

_API_KEY_TTL_FALLBACK = timedelta(hours=2)
_RENEWAL_MARGIN = timedelta(minutes=5)


def _jwt_expiry(token: object) -> datetime | None:
    """Lê ``exp`` de um JWT sem verificar a assinatura (apenas validade)."""
    if not isinstance(token, str) or token.count(".") < 2:
        return None
    payload = token.split(".")[1]
    try:
        padded = payload + "=" * (-len(payload) % 4)
        decoded = json.loads(base64.urlsafe_b64decode(padded.encode("ascii")))
        exp = decoded.get("exp")
        if isinstance(exp, (int, float)):
            return datetime.fromtimestamp(float(exp), tz=timezone.utc)
    except Exception:  # noqa: BLE001 - formato inesperado cai no fallback
        return None
    return None


def connect_token_expiry(token: object, fallback: datetime) -> datetime:
    return _jwt_expiry(token) or fallback


def _classify_kind(status: int, code_description: str) -> str:
    upper = code_description.upper()
    if "USER_AUTHORIZATION_EXPIRED" in upper or (
        "EXPIRED" in upper
        and ("CONSENT" in upper or "AUTHORIZATION" in upper)
    ):
        return "consent_expired"
    if "REVOKED" in upper or "REVOKE" in upper:
        return "consent_revoked"
    if status == 429 or "RATE_LIMIT" in upper:
        return "rate_limit"
    if 300 <= status < 400:
        return "invalid_response"
    if status == 404:
        return "not_found"
    if status in (401, 403):
        return "auth"
    if status == 408 or status == 409 or status >= 500:
        return "transient"
    if (
        "LOGIN" in upper
        or "INVALID_CREDENTIAL" in upper
        or "UNAUTHORIZED" in upper
    ):
        return "auth"
    if status in (400, 422):
        return "invalid_response"
    return "other"


class PluggyClient:
    def __init__(
        self,
        settings: Settings,
        transport: httpx.BaseTransport | None = None,
        http_client: httpx.Client | None = None,
    ) -> None:
        self._settings = settings
        self._api_key: str | None = None
        self._api_key_expires_at: datetime | None = None
        self._lock = threading.Lock()
        if http_client is not None:
            self._client = http_client
        else:
            self._client = httpx.Client(
                base_url=settings.pluggy_base_url,
                timeout=httpx.Timeout(settings.http_timeout_seconds),
                follow_redirects=False,
                transport=transport,
                headers={"Accept": "application/json"},
            )

    def close(self) -> None:
        self._client.close()

    # -- transporte -------------------------------------------------------

    def _send(
        self,
        method: str,
        path: str,
        params: dict | None = None,
        json_body: dict | None = None,
        headers: dict | None = None,
    ) -> httpx.Response:
        # Fase 8B (8.4): leitura em fluxo com teto — acima de
        # `max_response_bytes` a resposta é recusada sem materializar
        # o corpo inteiro em memória.
        try:
            with self._client.stream(
                method,
                path,
                params=params,
                json=json_body,
                headers=headers,
            ) as response:
                chunks: list[bytes] = []
                total = 0
                for chunk in response.iter_bytes():
                    total += len(chunk)
                    if total > self._settings.max_response_bytes:
                        raise PluggyError(
                            "invalid_response", "PROVIDER_RESPONSE_TOO_LARGE"
                        )
                    chunks.append(chunk)
                return httpx.Response(
                    status_code=response.status_code,
                    headers=response.headers,
                    content=b"".join(chunks),
                    request=response.request,
                )
        except PluggyError:
            raise
        except httpx.HTTPError as exc:
            raise PluggyError("transient", "PLUGGY_UNAVAILABLE") from exc

    def _classify_response(self, response: httpx.Response) -> PluggyError:
        code_description = ""
        try:
            body = response.json()
        except ValueError:
            body = None
        if isinstance(body, dict):
            raw = body.get("codeDescription") or body.get("code_description") or ""
            if isinstance(raw, str) and re.fullmatch(r"[A-Za-z0-9_. -]+", raw):
                code_description = raw.strip()[:80]
        kind = _classify_kind(response.status_code, code_description)
        code = code_description.upper().replace(" ", "_") or {
            "auth": "PLUGGY_AUTH_FAILED",
            "consent_expired": "CONSENT_EXPIRED",
            "consent_revoked": "CONSENT_REVOKED",
            "transient": "PLUGGY_UNAVAILABLE",
            "rate_limit": "PROVIDER_RATE_LIMITED",
            "configuration": "GATEWAY_NOT_CONFIGURED",
            "invalid_response": "PROVIDER_INVALID_RESPONSE",
            "not_found": "NOT_FOUND",
            "other": "PLUGGY_REQUEST_FAILED",
        }[kind]
        return PluggyError(
            kind,
            code,
            http_status=response.status_code,
            code_description=code_description or None,
        )

    def _api_key_value(self, force_renew: bool = False) -> str:
        with self._lock:
            now = utcnow()
            if (
                not force_renew
                and self._api_key
                and self._api_key_expires_at is not None
                and self._api_key_expires_at - now > _RENEWAL_MARGIN
            ):
                return self._api_key
            if not self._settings.pluggy_configured:
                raise PluggyError("configuration", "PLUGGY_NOT_CONFIGURED")
            response = self._send(
                "POST",
                "/auth",
                json_body={
                    "clientId": self._settings.pluggy_client_id,
                    "clientSecret": self._settings.pluggy_client_secret,
                },
            )
            if response.status_code >= 400 or response.status_code >= 300:
                raise self._classify_response(response)
            try:
                body = response.json()
            except ValueError as exc:
                raise PluggyError(
                    "invalid_response", "PLUGGY_INVALID_AUTH_RESPONSE"
                ) from exc
            api_key = body.get("apiKey") if isinstance(body, dict) else None
            if not isinstance(api_key, str) or not api_key:
                raise PluggyError(
                    "invalid_response", "PLUGGY_INVALID_AUTH_RESPONSE"
                )
            self._api_key = api_key
            self._api_key_expires_at = _jwt_expiry(api_key) or (
                utcnow() + _API_KEY_TTL_FALLBACK
            )
            return api_key

    def _request_json(
        self,
        method: str,
        path: str,
        params: dict | None = None,
        json_body: dict | None = None,
    ) -> object:
        api_key = self._api_key_value()
        response = self._send(
            method,
            path,
            params=params,
            json_body=json_body,
            headers={"X-API-KEY": api_key},
        )
        if response.status_code in (401, 403):
            api_key = self._api_key_value(force_renew=True)
            response = self._send(
                method,
                path,
                params=params,
                json_body=json_body,
                headers={"X-API-KEY": api_key},
            )
        if response.status_code >= 300:
            raise self._classify_response(response)
        try:
            return response.json()
        except ValueError as exc:
            raise PluggyError(
                "invalid_response", "PROVIDER_INVALID_RESPONSE"
            ) from exc

    # -- paginação ----------------------------------------------------------

    @staticmethod
    def _results(data: object) -> list:
        if isinstance(data, list):
            return data
        if isinstance(data, dict) and isinstance(data.get("results"), list):
            return data["results"]
        raise PluggyError("invalid_response", "PROVIDER_INVALID_RESPONSE")

    @staticmethod
    def _unwrap(data: object) -> dict:
        if isinstance(data, dict):
            inner = data.get("data")
            if isinstance(inner, dict) and len(data) == 1:
                return inner
            return data
        raise PluggyError("invalid_response", "PROVIDER_INVALID_RESPONSE")

    def _get_paged(self, path: str, params: dict) -> list:
        collected: list = []
        page = 1
        while True:
            if page > self._settings.max_pages:
                raise PluggyError(
                    "invalid_response", "PAGINATION_LIMIT_EXCEEDED"
                )
            data = self._request_json(
                "GET",
                path,
                params={**params, "page": page, "pageSize": 500},
            )
            results = self._results(data)
            collected.extend(results)
            total_pages = data.get("totalPages") if isinstance(data, dict) else None
            if isinstance(total_pages, (int, float)) and not isinstance(
                total_pages, bool
            ):
                if page >= int(total_pages):
                    return collected
            elif len(results) < 500:
                return collected
            page += 1

    def _get_cursor(self, path: str, params: dict) -> list:
        collected: list = []
        seen_cursors: set[str] = set()
        after: str | None = None
        pages = 0
        while True:
            pages += 1
            if pages > self._settings.max_pages:
                raise PluggyError(
                    "invalid_response", "PAGINATION_LIMIT_EXCEEDED"
                )
            request_params = dict(params)
            if after is not None:
                request_params["after"] = after
            data = self._request_json("GET", path, params=request_params)
            collected.extend(self._results(data))
            nxt = data.get("next") if isinstance(data, dict) else None
            if not nxt:
                return collected
            query = parse_qs(urlparse(str(nxt)).query)
            values = query.get("after")
            if not values or not values[0]:
                raise PluggyError(
                    "invalid_response", "PROVIDER_INVALID_CURSOR"
                )
            after = values[0]
            if after in seen_cursors:
                raise PluggyError(
                    "invalid_response", "PAGINATION_LOOP_DETECTED"
                )
            seen_cursors.add(after)

    # -- API ----------------------------------------------------------------

    def create_connect_token(
        self,
        item_id: str | None = None,
        products: list[str] | None = None,
        client_user_id: str | None = None,
        oauth_redirect_uri: str | None = None,
    ) -> str:
        options: dict = {}
        if products:
            options["products"] = list(products)
        if client_user_id:
            options["clientUserId"] = client_user_id
        if oauth_redirect_uri:
            options["oauthRedirectUri"] = oauth_redirect_uri
        body: dict = {}
        if item_id:
            body["itemId"] = item_id
        if options:
            body["options"] = options
        data = self._unwrap(self._request_json("POST", "/connect_token", json_body=body))
        token = data.get("accessToken")
        if not isinstance(token, str) or not token:
            raise PluggyError(
                "invalid_response", "PLUGGY_INVALID_CONNECT_TOKEN_RESPONSE"
            )
        return token

    def list_connectors(self) -> list:
        # Brasil sem filtro sandbox: `sandbox=true` restringiria o catálogo
        # só a conectores sandbox. A Pluggy aceita `countries=BR`
        # (style=form, explode=false); a normalização classifica cada
        # conector (Open Finance, direto/Meu Pluggy ou sandbox).
        return self._get_paged("/connectors", {"countries": "BR"})

    def get_connector(self, connector_id: object) -> dict:
        try:
            numeric_id = int(str(connector_id).strip())
        except (TypeError, ValueError) as exc:
            raise PluggyError("not_found", "CONNECTOR_NOT_FOUND") from exc
        return self._unwrap(
            self._request_json("GET", f"/connectors/{numeric_id}")
        )

    def get_item(self, item_id: str) -> dict:
        return self._unwrap(
            self._request_json("GET", f"/items/{quote(str(item_id), safe='')}")
        )

    def delete_item(self, item_id: str) -> None:
        self._request_json(
            "DELETE", f"/items/{quote(str(item_id), safe='')}"
        )

    def list_accounts(self, item_id: str) -> list:
        return self._get_paged("/accounts", {"itemId": item_id})

    def list_bills(self, account_id: str) -> list:
        return self._get_paged("/bills", {"accountId": account_id})

    def list_transactions(self, account_id: str, date_from: str) -> list:
        return self._get_cursor(
            "/v2/transactions",
            {"accountId": account_id, "dateFrom": date_from},
        )

    def list_investments(self, item_id: str) -> list:
        return self._get_cursor("/v2/investments", {"itemId": item_id})

    def list_loans(self, item_id: str) -> list:
        # Operações de crédito (Fase 3.6): listagem paginada por página,
        # como contas; limites/erros seguem o mesmo `_get_paged`.
        return self._get_paged("/loans", {"itemId": item_id})
