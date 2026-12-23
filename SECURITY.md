# Segurança e privacidade

## Comunicar uma vulnerabilidade

Na aba **Security** do GitHub, procure **Report a vulnerability**. Se a opção estiver desabilitada, peça ao mantenedor um canal privado sem revelar a falha em público. Não publique detalhes de exploração em issues ou pull requests.

Informe a versão do aplicativo, distribuição Linux, impacto, pré-condições e passos mínimos com dados fictícios. Remova nomes, saldos, identificadores, URLs de autorização, tokens e caminhos pessoais. Nunca envie o banco, backups, extratos reais, chaves ou senhas.

## Limites de proteção

- Cada espaço usa um banco SQLCipher próprio. No Linux, o diretório padrão é `~/.local/share/br.app.patrimonio/`, sujeito a `XDG_DATA_HOME`. O índice `spaces.json` contém nomes e datas em texto claro.
- Um PIN restringe o acesso pela aplicação. A senha mestra protege o espaço inteiro; perfis não possuem chaves criptográficas independentes. Use espaços separados quando precisar de senhas distintas.
- Bloqueie o espaço ao sair. Ocultar valores na interface não fecha o banco. Credenciais salvas no cofre do sistema operacional podem permanecer disponíveis entre sessões e espaços.
- Exportações CSV podem conter dados pessoais em texto claro. Proteja também capturas de tela, pastas compartilhadas e o banco SQLite do gateway.
- Para IA externa, revise a pergunta e os dados autorizados antes do envio. No Open Finance, verifique o provedor e as permissões de consentimento. Revogar uma conexão preserva os registros já importados.

## Em caso de exposição

Revogue tokens e credenciais no provedor, interrompa o compartilhamento de arquivos e avalie quais cópias foram acessadas. Alterar a senha atual não revoga cópias antigas. Se um segredo chegou ao GitHub, faça a rotação imediatamente, mesmo que o arquivo já tenha sido excluído.

Consulte também [backup e recuperação](docs/BACKUP.md) e [rotação de chaves](CONTRIBUTING.md#rotação-de-chaves).

## Limites técnicos

### Limites de importação (OFX/CSV/XLSX)

Limites consistentes nos três formatos, validados por **extensão e
conteúdo** antes de qualquer gravação — em recusa, **nada é alterado no
cofre** (nem documento, nem livro, nem auditoria):

| Limite | Valor | Onde |
|---|---|---|
| Tamanho do arquivo | 20 MiB | `validateImportFile` (`src/imports/parser.ts`), backend XLSX (`import_xlsx.rs`) |
| Linhas/movimentações | 50.000 | `csv`/`ofx`/`buildPreviewRows` (frontend) e `import_batch` (backend) |
| Extensão | só `.csv`, `.ofx`, `.xlsx` (caixa ignorada) | idem; `.xlsm`/`.xls`/PDF/outros são recusados |
| Conteúdo | vazio ou só espaços é recusado; XLSX exige assinatura ZIP | frontend (`csv`/`ofx`) e backend (`import_xlsx.rs`) |
| Campos por linha (backend) | descrição ≤ 1.000 caracteres; `externalId` ≤ 200; data `AAAA-MM-DD` estrita | `import_batch` em `domain.rs` |

O fluxo XLSX de **20 MiB/50.000 linhas** já existia no backend e foi
mantido; CSV/OFX ganharam a mesma validação no parser e na tela
**Importações**, e o lote inteiro é revalidado no backend
(`import_batch` recusa lote vazio, > 50.000 linhas, descrições/ids
longos e datas não estritas) — a interface não é a única fronteira.

### WebView e integrações

A [configuração Tauri](src-tauri/tauri.conf.json) restringe scripts ao próprio app e à CDN `cdn.pluggy.ai`. O Pluggy Connect usa quadros, imagens e conexões HTTPS/WSS nos domínios permitidos da Pluggy. A abertura de janelas para autorização também é limitada a esses domínios. Revise essas permissões antes de mudar de provedor. A IA e o [atualizador](CONTRIBUTING.md#assinatura-e-atualizações) fazem requisições pelo Rust.

### Clientes HTTP: timeouts, limites e redirecionamentos

Todos os clientes bloqueantes seguem redirecionamentos **desabilitados**
(`Policy::none()` / `follow_redirects=False`), para que credenciais
nunca sejam encaminhadas a outro host:

| Cliente | Timeout total / conexão | Limite de resposta | Limite de requisição |
|---|---|---|---|
| IA (`ai/protocol.rs`) | 120 s / 10 s | 4 MiB (`Content-Length` + leitura limitada) | 8 MiB (corpo serializado; acima recusa antes do envio) |
| Gateway Open Finance, desktop (`open_finance/provider.rs`) | 30 s / 10 s | 8 MiB (leitura limitada) | corpos pequenos do contrato `/v1` |
| Gateway → Pluggy (`services/open-finance-gateway/app/pluggy.py`) | `HTTP_TIMEOUT_SECONDS` (padrão 20 s) | `MAX_RESPONSE_BYTES` (padrão 8 MiB, leitura em fluxo) | paginação com `MAX_PAGES`, cursor com detecção de loop |

Erros de rede continuam classificados sem detalhes internos (mensagens
genéricas em português); respostas acima do limite viram erro claro,
nunca truncamento silencioso.

### Gateway Open Finance (HTTP de entrada)

- **Payload:** `POST`/`PUT`/`PATCH`/`DELETE` com `Content-Length`
  declarado acima de **64 KiB** são recusados com `413`
  (`PAYLOAD_TOO_LARGE`) antes das rotas — os corpos do contrato são
  JSON pequenos (criar conexão, completar sessão). Corpos *chunked*
  sem `Content-Length` não são contados pelo middleware (limitação
  conhecida; o servidor/proxy à frente pode impor o seu limite).
- **Resposta da API:** `Content-Security-Policy: default-src 'none'`
  (JSON nunca é renderizado), `X-Frame-Options: DENY`,
  `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`,
  `Cache-Control: no-store`.
- **Página `/connect/{id}`:** CSP própria e mínima para o widget —
  scripts apenas de `https://cdn.pluggy.ai` (+ o script inline da
  página, legado do widget), estilos inline, conexões e quadros apenas
  para `*.pluggy.ai`, `frame-ancestors 'none'`. Se o widget passar a
  exigir outro host, ajuste aqui e no teste
  `test_security_headers_and_csp`.

### Redação de logs e segredos

Auditoria realizada nesta fase (busca por `println`/`eprintln`/`log` no
Rust e nos caminhos do gateway):

- **Desktop (Rust):** não há logging de dados. Os únicos `eprintln` são
  os tempos do teste de carga manual (`load_test.rs`, nenhum dado).
  Chaves de API vivem no cofre do SO/memória; token do gateway só na
  sessão; PINs só como hash Argon2id. A auditoria detalhada (8A) redige
  recursivamente chaves secretas no antes/depois — coberto por testes.
- **Gateway (Python):** o middleware remove o `session_id` (credencial
  de curta duração) do `scope` usado pelos logs de acesso, e o cliente
  Pluggy nunca loga segredos/tokens. O teste
  `test_secret_never_leaks_in_responses_logs_or_store` verifica que
  segredo e token não aparecem em respostas, logs (`caplog`) nem no arquivo do banco.
