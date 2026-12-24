# Patrimônio

## Execução local

- Na raiz, use `npm ci` (CI: Node 22). Se faltar Cargo e existir `.tools/env`, execute `source .tools/env` na raiz, no mesmo shell do comando: os caminhos usam `$PWD`. Esse arquivo é local e ignorado pelo Git. Para uma instalação limpa, veja [dependências nativas](CONTRIBUTING.md#preparar-o-ambiente).
- `npm run desktop` já inicia o Vite na porta fixa 1420. `npm run dev` sozinho não oferece IPC nem acesso ao cofre.
- Para testar a interface com dados fictícios, execute `sandbox=$(mktemp -d)` e depois `XDG_DATA_HOME="$sandbox/data" XDG_CONFIG_HOME="$sandbox/config" npm run desktop`. O cofre de credenciais do sistema continua compartilhado; use o provedor de demonstração.

## Onde alterar

- `src/api.ts` encaminha comandos por nome e retorna `Promise<any>`. Confira argumentos e respostas entre os chamadores, `src/contract.ts` e `src-tauri/src/main.rs`. Registre novos comandos em `tauri::generate_handler!`.
- O documento da família é a fonte dos saldos. O snapshot é filtrado por perfil antes dos cálculos. Preserve a autorização em `Vault::execute_for` e `domain::execute_as` e a transação única para documento, partidas e auditoria.
- Ao criar coleções, confira `domain::COLLECTIONS`, `family::ALL_COLLECTIONS` e o [checklist de persistência](CONTRIBUTING.md#persistência), inclusive permissões, sincronização e backups antigos. Use centavos inteiros para valores monetários. Acrescente migrações em `src-tauri/migrations/` sem editar as publicadas.
- Para notificações assíncronas, capture `getSessionToken()` antes do `await` e confira `isSessionCurrent` antes de notificar. Veja [quando usar Snackbar ou Alert](CONTRIBUTING.md#notificações).

## Verificação

- Interface: `npm test -- tests/spaces.test.tsx` para um arquivo; `npm test` para a suíte. Testes de DOM usam `// @vitest-environment jsdom` no topo e IPC simulado. `npm run build` verifica tipos em `src/` e `tests/` antes de gerar `dist/`.
- Rust: `cargo test --locked --manifest-path src-tauri/Cargo.toml family::tests`. Remova `family::tests` para a suíte normal ou substitua por `-- --ignored load_test` para os testes de 100 mil lançamentos.
- Gateway opcional: em `services/open-finance-gateway/`, use um ambiente virtual Python 3.12 com `python -m pip install -r requirements.txt` e `python -m pytest tests -q`. Os testes dispensam credenciais da Pluggy.
- Versão: `python3 scripts/check-version.py` na raiz (Python 3.11+) confere os manifestos npm, Cargo e Tauri, ambos os lockfiles e a tag `vX.Y.Z` no CI.
- Pacote Linux: `npm run tauri -- build --ci --bundles deb` executa o build da interface e recompila o desktop. `npm run build` sozinho deixa o binário anterior intacto.
