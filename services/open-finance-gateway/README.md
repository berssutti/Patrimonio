# Gateway Open Finance do Patrimônio

Backend opcional em Python/FastAPI que fala com a Pluggy e guarda
`PLUGGY_CLIENT_ID`/`PLUGGY_CLIENT_SECRET` somente no servidor. Nesse modo, o aplicativo
desktop nunca recebe essas credenciais. Sem gateway configurado, o
Patrimônio continua funcionando offline (provedor `demo`).

Veja o [contrato HTTP](#contrato-http), os [comandos do desktop](#contrato-entre-frontend-e-rust) e a [configuração no aplicativo](../../docs/INTEGRACOES.md#open-finance).

## Como executar localmente

Requer Python 3.11+.

```bash
cd services/open-finance-gateway
python3 -m venv .venv
. .venv/bin/activate
pip install -r requirements.txt

export PLUGGY_CLIENT_ID=...
export PLUGGY_CLIENT_SECRET=...
export PATRIMONIO_GATEWAY_TOKEN=um-token-local-opcional
export PUBLIC_BASE_URL=http://127.0.0.1:8787

uvicorn app.main:app --host 127.0.0.1 --port 8787
```

Sem credenciais da Pluggy o servidor sobe e `/health` responde, mas as rotas
`/v1/*` que chamam a Pluggy retornam erro `configuration` no envelope padrão.
Sem `PATRIMONIO_GATEWAY_TOKEN`, as rotas `/v1/*` são atendidas sem Bearer —
use isso **apenas** para desenvolvimento local em loopback.

Carregue variáveis de um arquivo `.env` com a sua ferramenta favorita (ver
`.env.example`); o serviço não lê `.env` sozinho.

## Variáveis de ambiente

| Variável | Obrigatória | Descrição |
|---|---|---|
| `PLUGGY_CLIENT_ID` | sim (para uso real) | Client ID da aplicação Pluggy. |
| `PLUGGY_CLIENT_SECRET` | sim (para uso real) | Client secret da Pluggy. Somente no servidor. |
| `PATRIMONIO_GATEWAY_TOKEN` | não | Se definido, todas as rotas `/v1/*` de API exigem `Authorization: Bearer <token>` (comparação em tempo constante). A página `/connect/{id}` e o complete usam a sessão, não o Bearer. |
| `PUBLIC_BASE_URL` | não | Base pública do gateway para montar `authorizationUrl`. Padrão `http://127.0.0.1:8787`. |
| `PLUGGY_BASE_URL` | não | Base da API Pluggy. Padrão `https://api.pluggy.ai`. Útil para apontar a testes locais. |
| `GATEWAY_DB_PATH` | não | SQLite local (sessões/mapeamentos). Padrão `data/gateway.db` dentro do serviço. Aliases aceitos: `OPEN_FINANCE_GATEWAY_DB`, `DATABASE_PATH`. |
| `HTTP_TIMEOUT_SECONDS` | não | Timeout das chamadas à Pluggy (padrão 20s). |
| `MAX_PAGES` | não | Limite de páginas por listagem (padrão 100). |
| `CONNECT_SESSION_TTL_MINUTES` | não | Validade de reserva da sessão quando o token não traz `exp` (padrão 30min, igual à validade usual do Connect Token). |
| `SYNC_WINDOW_DAYS` | não | Janela de transações de cada sync (padrão 365 dias → `windowFrom`). |

## Endpoints

Erros sempre no envelope `{ "error": { "code", "message", "kind" } }`, com
`kind` em `auth|consent_expired|consent_revoked|transient|rate_limit|configuration|invalid_response|not_found|other`.

| Rota | Descrição |
|---|---|
| `GET /health` | `{ "ok": true }` (sem autenticação). |
| `GET /v1/institutions` | Catálogo normalizado dos conectores Pluggy do Brasil (`GET /connectors?countries=BR`, paginado; **sem** `sandbox=true`, que restringiria o catálogo a conectores sandbox): `{id,name,provider:"gateway",isSandbox,supports,note}`. `supports` deriva de `ACCOUNTS/CREDIT_CARDS/TRANSACTIONS/INVESTMENTS`. Inclui Open Finance, Meu Pluggy/diretos e sandbox quando a Pluggy os devolve, classificados por `note`/`isSandbox`. |
| `POST /v1/connections` `{institutionId, permissions}` | Cria a conexão local, gera um Connect Token na Pluggy e devolve `{id,status:"pending_authorization",authorizationUrl}`. |
| `GET /connect/{session_id}` | Página hospedada pelo gateway com o Pluggy Connect Widget (CDN oficial). No `onSuccess`, chama o complete com `{itemId}` e mostra confirmação. |
| `POST /v1/connect-sessions/{id}/complete` `{itemId}` | Sem Bearer (protegido pelo ID de sessão não adivinhável). Valida conector e (no reconnect) o item esperado, exige status válido na Pluggy e ativa a conexão. Sessão concluída não pode ser reutilizada (409). |
| `GET /v1/connections/{id}` | `{id,status,authorizationUrl,expiresAt,reason}`; consulta o item na Pluggy quando ativo/reconexão necessária. |
| `POST /v1/connections/{id}/reconnect` | Com item válido: novo Connect Token de **update** (`itemId` existente) e nova página. Se `revoked` ou sem item: nova autorização (`mode=create`, novo item na Pluggy) vinculada ao mesmo `id` local, com `provider_item_id`/`expires_at` antigos limpos. Devolve `pending_authorization` + `authorizationUrl` nos dois casos. |
| `DELETE /v1/connections/{id}` | Remove o item na Pluggy (404 vira sucesso), cancela sessões pendentes e marca `revoked`. Devolve `{ok:true}`. |
| `POST /v1/connections/{id}/sync` | Snapshot normalizado completo (contas, cartões com faturas/pagamentos, investimentos, operações de crédito, transações com sinais corretos, `windowFrom`, `complete`, `warnings`). Falhas por produto viram `warnings` + `complete:false`; falha fundacional/consentimento vira erro classificado. Com só `transactions` (sem `accounts`), as contas bancárias ainda são devolvidas para resolver `accountExternalId`; cartões só com `cards`; operações de crédito só com `loans` (produto `LOANS`, via `GET /loans` paginado), com as contas bancárias junto para resolver `accountExternalId` e falha virando `loans_unavailable`. `balance` de cartão mantém o sinal da Pluggy (positivo=dívida, negativo=crédito); o desktop usa `-balance`. |

## Segurança

- Segredos só em variáveis de ambiente do servidor. A API key da Pluggy
  (obtida via `POST /auth`, validade ~2h) fica apenas em memória, é renovada
  com margem antes de expirar e uma vez em caso de 401/403.
- Nada de segredo, token ou dado financeiro completo é logado. Os IDs de
  sessão são redigidos dos logs de acesso (`<redacted>`).
- Persistência SQLite local apenas com mapeamentos (instituição, item da
  Pluggy, permissões, status e expiração do consentimento). Credenciais
  bancárias nunca passam pelo gateway. O Connect Token fica no banco apenas
  enquanto a sessão está pendente e é apagado ao concluir/expirar/falhar/revogar.
- Cliente HTTP sem redirecionamentos automáticos, com timeouts, limites de
  paginação e proteção contra loops de cursor.
- A página `/connect/{id}` escapa textos (nome da instituição) contra HTML
  injetado e só interpola via `textContent` no DOM.
- Respostas com `Cache-Control: no-store`.

## Testes

```bash
cd services/open-finance-gateway
python3 -m pytest tests -q
```

Os testes usam um cliente Pluggy falso e `httpx.MockTransport`: nenhuma
chamada de rede real acontece.

## Limites conhecidos

- Uma instância/escrita SQLite local: não foi desenhado para múltiplos
  workers/processos compartilhando o mesmo banco. Rode com um único processo
  (`uvicorn app.main:app`, sem `--workers` > 1) ou com bancos separados.
- Sem webhooks: o status é consultado sob demanda (`GET /v1/connections/{id}`
  e no início do sync).
- A janela de transações é fixa por sync (`SYNC_WINDOW_DAYS`, padrão 365 dias);
  a idempotência é responsabilidade do cliente, que deduplica por
  identificador externo.
- Operações de crédito dependem de o conector declarar o produto `LOANS`
  na Pluggy; sem suporte, `loans` vem vazio (ou `loans_unavailable` em
  falha) sem afetar os demais produtos. Câmbio e contas internacionais
  seguem a cobertura do conector: a moeda original é preservada na
  normalização e a conversão é manual no desktop.
- Em produção, sirva atrás de HTTPS, defina `PATRIMONIO_GATEWAY_TOKEN`,
  restrinja a rede apenas ao desktop/usuários pretendidos e registre
  `PUBLIC_BASE_URL` com o domínio público do gateway (a Pluggy também exige
  domínios permitidos para o Connect Widget conforme a configuração da
  aplicação no painel da Pluggy).

## Roteiro de validação em sandbox (sem credenciais reais no repositório)

1. Crie uma aplicação no painel da Pluggy e use os conectores de sandbox
   (p. ex. Pluggy Bank) com dados sintéticos — nunca um item pessoal.
2. Suba o gateway localmente com as variáveis do serviço apontando para
   `PUBLIC_BASE_URL=http://127.0.0.1:8787` e cadastre `127.0.0.1` como
   domínio permitido do Connect Widget na aplicação, se o painel exigir.
3. No Patrimônio, configure a URL do gateway, liste instituições, crie uma
   conexão em uma instituição sandbox, conclua a autorização na página
   hospedada e sincronize; confira contas, transações, faturas e
   investimentos sintéticos no cofre local.
4. Teste revogação (pelo aplicativo e pelo banco), expiração de
   consentimento em sandbox e reconexão; remova as credenciais temporárias
   ao terminar. Nenhuma credencial real deve ser commitada em `.env`,
   código ou testes — a suíte automatizada usa apenas clientes falsos.

## Contrato HTTP

A tabela de [endpoints](#endpoints) descreve a autenticação e as rotas. O token Bearer do gateway é independente da chave da Pluggy. A conclusão de uma autorização usa o identificador temporário da sessão.

Exemplo de resposta normalizada de `POST /v1/connections/{id}/sync`:

```json
{
  "institutionName": "Banco Exemplo",
  "accounts": [
    { "externalId": "acc-1", "name": "Conta Corrente", "kind": "checking", "currency": "BRL", "balance": 150000, "owner": "Titular", "number": "1234" }
  ],
  "cards": [
    { "externalId": "card-1", "name": "Cartão Exemplo", "currency": "BRL", "limit": 500000, "balance": 25000, "brand": "VISA", "last4": "1234", "closingDay": 25, "dueDay": 5, "bills": [] }
  ],
  "investments": [
    { "externalId": "inv-1", "name": "CDB Exemplo", "type": "FIXED_INCOME", "subtype": "CDB", "code": null, "isin": null, "currency": "BRL", "balance": 100000, "quantity": null, "unitPrice": null, "amountOriginal": 95000, "amountWithdrawal": 100000, "dueDate": "2028-01-01", "rateType": "CDI", "rate": "100", "fixedAnnualRate": "0", "issuer": "Banco Exemplo", "owner": "Titular", "referenceDate": "2026-12-22" }
  ],
  "loans": [
    { "externalId": "loan-1", "name": "Financiamento Exemplo", "accountExternalId": "acc-1", "type": "FINANCING", "principal": 1200000, "outstandingBalance": 1050050, "annualRateBps": 1250, "termMonths": 12, "paidInstallments": null, "system": "price", "currency": "BRL", "startDate": "2026-01-10", "dueDay": 15, "nextDueDate": "2027-01-15", "finalDueDate": null, "status": "ACTIVE" }
  ],
  "transactions": [
    { "externalId": "tx-1", "accountExternalId": "acc-1", "date": "2026-12-20", "description": "Mercado", "amount": 10000, "direction": "debit", "operationType": "PIX", "installmentNumber": null, "totalInstallments": null, "billId": null }
  ],
  "windowFrom": "2025-12-22",
  "complete": true,
  "warnings": []
}
```

Valores monetários do contrato normalizado são inteiros em centavos. Datas são civis `YYYY-MM-DD`. Em cartões, `balance` é a dívida em aberto: positivo indica valor devido e negativo indica crédito (pagamento a maior). Transações de cartão usam `direction: "debit"` para compras (aumentam a dívida) e `direction: "credit"` para pagamentos/estornos. `installmentNumber` e `totalInstallments` são opcionais. Quando a permissão `transactions` (ou `loans`) é solicitada, o gateway inclui as contas bancárias normalizadas mesmo que `accounts` não esteja marcada, porque o desktop precisa delas para resolver `accountExternalId`. Em `loans`, valores são centavos da moeda da operação, `annualRateBps` é a taxa anual em pontos-base (ou `null` quando o provedor não informa taxa reconhecível — nunca presumida), `outstandingBalance` é o saldo devedor em aberto e `system` é `price`/`sac` quando informado. Falha ao consultar `/loans` vira warning `loans_unavailable` com `loans: []` e `complete: false`, preservando o restante do snapshot. No desktop, operação completa (principal, taxa, prazo, início) vira conta `loan`; sem esses dados, passivo manual vinculado com o saldo informado; mudança de termos vira revisão `loan_changed` (ver `open_finance_review_resolve`).

## Arquitetura local

```text
OpenFinancePage (React)
  │ open_finance_*
  ▼
Rust open_finance
  ├─ GatewayProvider (HTTP) ──► services/open-finance-gateway ──► Pluggy
  ├─ PluggyDirectProvider (HTTP) ──► api.pluggy.ai (credenciais no cofre do SO)
  ├─ DemoProvider (offline, dados sintéticos)
  ├─ store.rs: conexões, consentimentos, vínculos, execuções, revisões (SQLCipher, esquema 4)
  └─ sync.rs: normalização → import_batch/reconcile → livro-razão local
```

O gateway mantém `PLUGGY_CLIENT_ID` e `PLUGGY_CLIENT_SECRET` somente no servidor. No modo direto, as credenciais ficam no cofre do sistema operacional e são lidas pelo Rust; o desktop nunca as inclui no banco, backup, logs ou estado devolvido à interface. O token opcional do gateway fica na sessão Rust, não no banco, backup ou logs. O assistente Pluggy Connect é carregado da CDN oficial no CSP do Tauri; o Connect Token de curta duração vive apenas na memória da tela durante a autorização.

## Contrato entre frontend e Rust

Todos os comandos Tauri abaixo são chamados pelo frontend via `call(nome, argumentos)`.

### `open_finance_overview()`

Retorna o estado público da integração, sem segredos:

```json
{
  "settings": {
    "gatewayUrl": "",
    "hasGatewayToken": false,
    "hasPluggyCredentials": false,
    "pluggyKeyStore": { "available": true, "backend": "os", "persistent": true, "warning": null }
  },
  "providers": [
    { "id": "demo", "label": "Demonstração offline", "configured": true, "description": "..." },
    { "id": "gateway", "label": "Gateway Open Finance", "configured": false, "description": "..." },
    { "id": "pluggy", "label": "Pluggy (conexão direta)", "configured": false, "description": "..." }
  ],
  "connections": [
    {
      "id": "uuid", "provider": "demo", "institutionId": "banco-horizonte",
      "institutionName": "Banco Horizonte", "status": "active",
      "statusReason": null, "permissions": ["accounts", "transactions", "cards", "loans", "investments"],
      "createdAt": "2026-12-22T12:00:00.000Z", "updatedAt": "2026-12-22T12:00:00.000Z",
      "lastSyncedAt": null, "nextRetryAt": null, "retryCount": 0,
      "lastErrorCode": null, "lastErrorMessage": null, "authorizationUrl": null,
      "autoSyncEnabled": true, "syncIntervalHours": 24, "nextAutoSyncAt": "2026-12-23T12:00:00.000Z",
      "consent": {
        "id": "uuid", "status": "active", "permissions": ["accounts", "transactions", "cards", "loans", "investments"],
        "grantedAt": "2026-12-22T12:00:00.000Z", "expiresAt": "2027-03-22T12:00:00.000Z",
        "revokedAt": null
      },
      "counts": { "accounts": 0, "cards": 0, "investments": 0, "transactions": 0, "loans": 0 }
    }
  ],
  "runs": [
    {
      "id": "uuid", "connectionId": "uuid", "trigger": "manual", "status": "success",
      "startedAt": "2026-12-22T12:01:00.000Z", "finishedAt": "2026-12-22T12:01:01.000Z",
      "durationMs": 1000, "counts": { "accountsCreated": 0, "accountsUpdated": 0, "cardsCreated": 0, "cardsUpdated": 0, "loansCreated": 0, "loansUpdated": 0, "investmentsCreated": 0, "investmentsUpdated": 0, "transactionsImported": 0, "transactionsSkipped": 0, "transactionsChanged": 0, "autoTransfers": 0, "autoRefunds": 0, "autoMatches": 0, "reviewsCreated": 0, "warnings": 0 },
      "errorCode": null, "errorMessage": null
    }
  ],
  "reviews": [
    {
      "id": "uuid", "connectionId": "uuid", "kind": "transaction_changed",
      "externalId": "ext-1", "localId": "tx-local", "title": "Transação alterada",
      "summary": "Mercado: R$ 100,00 → R$ 120,00",
      "before": { "amount": 10000, "date": "2026-12-01", "description": "Mercado", "direction": "debit" },
      "after": { "amount": 12000, "date": "2026-12-01", "description": "Mercado", "direction": "debit" },
      "status": "pending", "createdAt": "2026-12-22T12:01:01.000Z", "resolvedAt": null
    }
  ]
}
```

Estados de conexão: `pending_authorization`, `active`, `syncing`, `error`, `reconnect_required`, `revoked`.
Estados de consentimento: `pending`, `active`, `expired`, `revoked`.
Estados de revisão: `pending`, `approved`, `rejected`.
Estados de execução: `success`, `partial`, `failed`, `blocked`.
Permissões: `accounts`, `transactions`, `cards`, `loans`, `investments`.
`runs` é ordenado do mais recente para o mais antigo (limite de 100); `reviews` também.

### `open_finance_configure_gateway({ gatewayUrl, accessToken? })`

Valida a URL (`https://`; `http://` apenas para `localhost`, `127.0.0.1` ou `[::1]`), persiste a URL no cofre e, se `accessToken` for uma string não vazia, guarda o token somente na memória da sessão. Se a origem da URL mudar, o token anterior é descartado. Retorna o payload de `open_finance_overview`. `open_finance_clear_gateway_token()` remove o token da sessão e retorna o overview.

### `open_finance_configure_pluggy({ clientId?, clientSecret? })`

Valida e salva as credenciais da aplicação Pluggy no cofre do sistema operacional (serviço próprio do Open Finance), mantendo em memória na sessão. Em uma atualização é possível informar só o Client ID ou só o Client Secret — o outro é preservado; na primeira configuração ambos são obrigatórios. Segredos nunca voltam no overview, banco, backup ou logs. Retorna o overview (`settings.hasPluggyCredentials`, `settings.pluggyKeyStore`).

### `open_finance_clear_pluggy_credentials()`

Remove as credenciais da Pluggy da memória e do cofre do sistema operacional e retorna o overview.

### `open_finance_test_pluggy()`

Valida as credenciais configuradas com `POST /auth` na Pluggy (sem persistir token) e retorna `{ "ok": true }` ou erro classificado.

### `open_finance_pluggy_authorization({ connectionId })`

Para conexão do provedor `pluggy`, gera um Connect Token novo na Pluggy (não persistido; ~30 min). Com item existente usa atualização (`itemId`); se o item desapareceu na Pluggy, limpa o vínculo e cria autorização nova. Retorna `{ "connectToken", "includeSandbox", "institutionName", "update" }` para o assistente Pluggy Connect no aplicativo.

### `open_finance_complete_pluggy_connection({ connectionId, itemId })`

Conclui o assistente: busca o item na Pluggy, exige conector compatível (e item esperado em reconexão) e status válido, ativa conexão e consentimento com a expiração informada e retorna `{ "connection", "changed": true }`. O frontend então sincroniza.

### `open_finance_catalog({ provider })`

Retorna `{ "provider": "demo", "institutions": [ { "id": "...", "name": "...", "provider": "demo", "isSandbox": true, "supports": ["accounts", "transactions", "cards", "loans", "investments"], "note": "..." } ] }`. Para `gateway`, consulta o catálogo remoto e exige gateway configurado.

### `open_finance_connect({ provider, institutionId, permissions, institutionName? })`

Cria conexão e consentimento locais. `permissions` deve ser uma lista não vazia entre as cinco permissões. `institutionName` é opcional e permite exibir o nome legível da instituição enquanto uma conexão pelo gateway aguarda autorização; se ausente, o backend usa o identificador. Para `demo`, a conexão já fica `active` e retorna `{ "connection": {...}, "authorizationUrl": null }`. Para `gateway`, retorna `{ "connection": {...}, "authorizationUrl": "https://..." }` com estado `pending_authorization`; o usuário abre a URL no gateway, conclui a autorização na Pluggy e volta ao aplicativo.

### `open_finance_authorization_status({ connectionId })`

Consulta o provedor. Retorna `{ "connection": {...}, "changed": true|false }`. Quando a autorização pendente é concluída, ativa conexão e consentimento. Para `demo`, é idempotente e confirma o estado ativo.

### `open_finance_sync({ connectionId, force?, trigger? })`

Executa a sincronização (bloqueante fora da thread da UI). Em sucesso retorna o payload de `open_finance_overview`. Em falha retorna erro em texto e deixa o overview atualizado com a execução `failed` e o estado da conexão. `force: true` ignora a espera de `nextRetryAt`. `trigger` aceita `manual` (padrão), `auto` ou `retry`; a interface usa `auto` na atualização periódica ao abrir a tela e `retry` ao acionar *Tentar novamente*.

Regras:
- `pending_authorization`: recusa até concluir a autorização.
- `reconnect_required` / `revoked`: recusa e orienta reconectar/renovar consentimento.
- `error` com `nextRetryAt` futuro: recusa sem `force`.
- Consentimento ativo com `expiresAt` vencido: marca consentimento `expired`, conexão `reconnect_required`, registra execução `blocked` e retorna erro.
- Falha de autenticação/consentimento: conexão `reconnect_required` (ou `revoked` quando revogado), sem espera automática.
- Falha transitória/limite de taxa: conexão `error`, `retryCount += 1`, `nextRetryAt = agora + min(60 min, 5 min × 2^(retryCount-1))`.
- Produtos parciais: execução `partial`, conta e transações recebidas são aplicadas, conexão permanece `active`, avisos ficam em `counts.warnings` e `lastErrorCode = "PARTIAL_SYNC"`.
- Sucesso: execução `success`, conexão `active`, `retryCount = 0`, erros limpos, `lastSyncedAt` atualizado.

### `open_finance_review_resolve({ reviewId, decision })`

`decision`: `approve` ou `reject`. Retorna o overview atualizado. Aprovar uma alteração de transação aplica os novos campos no lançamento local e atualiza o snapshot externo; se o lançamento tiver sido conciliado ou alterado de forma incompatível, retorna erro sem alterar nada. Rejeitar mantém o dado local e registra a decisão. Para `loan_changed` (operação de crédito com termos alterados no provedor), aprovar aplica os novos termos no registro local vinculado (conta `loan` ou passivo manual, criando o outro tipo e removendo o antigo quando a categoria muda) e rejeitar mantém o registro local reconhecendo os termos do provedor como vistos, sem recriar a revisão.

### `open_finance_reconnect({ connectionId })`

Inicia nova autorização para conexão existente. Para `gateway`, retorna `{ "connection": {...}, "authorizationUrl": "https://..." }` com estado `pending_authorization` e motivo `reconnect`. Para `demo`, renova consentimento e retorna conexão `active`, `authorizationUrl: null`.

### `open_finance_revoke({ connectionId })`

Revoga o consentimento localmente (estado `revoked`, `revokedAt` preenchido), tenta revogar no provedor e interrompe sincronizações futuras. Preserva os dados financeiros já importados. Retorna o overview.

### `open_finance_set_sync_policy({ connectionId, autoSyncEnabled, syncIntervalHours? })`

`syncIntervalHours` aceita 6, 12 ou 24 (padrão 24). Retorna o overview. `nextAutoSyncAt` é calculado a partir de `lastSyncedAt` (ou `updatedAt`/`createdAt`) + intervalo. O frontend pode sincronizar conexões vencidas ao abrir a tela; não há processo em segundo plano com o aplicativo fechado.
