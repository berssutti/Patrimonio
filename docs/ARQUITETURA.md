# Arquitetura do Patrimônio

```mermaid
flowchart TD
  UI[React e TypeScript] -->|IPC Tauri| CMD[Comandos Rust]
  CMD --> AUTH[Sessão e permissões]
  AUTH --> DOM[Domínio financeiro]
  DOM --> V[Cofre SQLCipher por espaço]
  AUTH --> AI[Assistente de leitura]
  AUTH --> OF[Open Finance]
  OF -->|sincronização| DOM
  V --> B[Backup criptografado]
```

## Onde alterar cada parte

| Área | Entrada | Responsabilidade |
|---|---|---|
| Interface | `src/App.tsx`, `src/features/`, `src/imports/` | Navegação, formulários, gráficos ECharts, prévia e conciliação |
| Comunicação | `src/api.ts`, `src/contract.ts`, `src-tauri/src/main.rs` | Tipos do snapshot e comandos IPC; o navegador isolado não abre o cofre |
| Domínio | `src-tauri/src/domain.rs`, `domain/`, `returns.rs` | Validações, saldos, posições, diagnóstico, simulações e projeções |
| Acesso | `family.rs`, `vault.rs` | Sessão, visibilidade, leitura e escrita por perfil |
| Persistência | `vault.rs`, `ledger.rs`, `audit.rs`, `src-tauri/migrations/` | Documento financeiro, partidas, histórico e migrações |
| Recuperação | `backup.rs`, `integrity.rs`, `trash.rs` | Cópias, conferência, referências e restauração de movimentações |
| Integrações | `ai/`, `open_finance/`, `device_sync.rs`, `updater.rs` | Provedores opcionais, pacotes entre dispositivos e verificação de versões |

Os caminhos Rust abreviados são relativos a `src-tauri/src/`.

## Da operação à tela

1. A interface envia uma ação e seus parâmetros. O backend resolve o perfil ativo e valida módulo, permissão de escrita, titularidade e referências. Ocultar um botão é apenas uma conveniência de interface.
2. `Vault::execute_for` e `domain::execute_as` aplicam as regras de acesso. O documento JSON da família é a fonte dos saldos e projeções. O snapshot é a representação calculada para o perfil: recursos ocultos são filtrados antes de calcular os resultados visíveis.
3. Nas alterações financeiras, documento, livro-razão e auditoria participam da mesma transação SQLite. Se a conferência falhar, a escrita é revertida. Consultas e simulações não lançam movimentações.
4. A interface recebe o snapshot permitido. O assistente trabalha com essa visão e ainda aplica as restrições de privacidade da consulta.

## Livro-razão e precisão

Os saldos são derivados do saldo inicial e dos lançamentos. O motor gera duas partidas de sinais opostos por evento realizado. Transferências ligam duas contas, aportes e resgates usam uma posição como contrapartida. O crédito de estorno recompõe o saldo e reduz despesa. Linhas canceladas pela conciliação são preservadas para reversão e ficam fora dos totais. A trilha de operações guarda identificadores, enquanto o registro de conciliação conserva os estados necessários para desfazer a mudança. A gravação e auditoria compartilham uma transação SQL.

Valores monetários são inteiros em centavos. A interface valida o limite de inteiro exato do JavaScript em values.ts. Na carteira, preços, câmbio e quantidades usam escala decimal de oito casas. O cálculo intermediário usa i128 com operações verificadas e arredondamento para o centavo mais próximo, com empate afastado de zero. Não inferir uma taxa de câmbio ausente. Taxas de retorno e simulações são estimativas e não geram lançamentos. Preservar nos testes o rateio de centavos entre parcelas e a igualdade entre patrimônio consolidado, posição e caixa.

O livro (`journal_entries`, `postings`) espelha o documento com abertura por conta e contrapartidas. Cancelamentos e exclusões usam reversões. A conferência compara os lançamentos com os saldos por conta e moeda. Em **Configurações → Auditoria**, um administrador pode verificar e reconstruir o livro a partir do documento. A reconstrução é auditada; não corrige dados de origem incorretos.

## Cofres, migrações e sincronização

O esquema atual é **8**. Cada espaço tem seu próprio banco SQLCipher. A chave aleatória de dados é protegida com Argon2id e XChaCha20-Poly1305. O índice `spaces.json` mantém nomes e datas fora do banco. As tabelas auxiliares incluem conversas e consumo de IA, consentimentos e execuções bancárias, histórico de sincronização, livro e auditoria. A migração de um cofre antigo ocorre em uma cópia, validada antes da ativação. Preserve as migrações publicadas e siga o [checklist de persistência](../CONTRIBUTING.md#persistência).

A sincronização entre dispositivos mescla registros do documento por identificador e `updatedAt`, com desempate determinístico e marcadores de exclusão. Um backup inclui também as tabelas do banco. Consulte [recuperação](BACKUP.md) e o [contrato de família](#contrato-de-família).

## Dados externos

- **Extratos:** `src/imports/parser.ts` processa CSV/OFX; `import_xlsx.rs` lê planilhas. O backend valida novamente o lote. Consulte os [limites de entrada](../SECURITY.md#limites-técnicos).
- **Open Finance:** os provedores demo, gateway e Pluggy direto devolvem dados normalizados. O identificador externo evita duplicações. Mudanças em operações já importadas podem exigir revisão. Crédito com termos completos gera conta de financiamento; sem eles, o saldo informado gera um passivo. Veja o [contrato HTTP e IPC](../services/open-finance-gateway/README.md#contrato-http).
- **IA:** `ai/tools.rs` expõe consultas de leitura, `privacy.rs` controla o conteúdo permitido, `protocol.rs` adapta a API e `keyring.rs` acessa o cofre do sistema. Conversas e relatórios ficam separados do documento financeiro. Veja [configuração e privacidade](INTEGRACOES.md#assistente-de-ia).

## Contrato de família

### Modelo de dados (documento da família)

Novas coleções no documento JSON (`household.document`), inicializadas
automaticamente em cofres antigos:

- `users`: perfil (`id`, `name`, `role`, `memberId?`, `active`, `pinHash?`,
  `permissions`, `createdAt`, `updatedAt`, `createdBy?`). `pinHash` nunca sai do
  backend; a interface recebe `hasPin`.
- `goalContributions`: aporte a objetivo (`goalId`, `memberId`, `amount` em
  centavos, `date`, `note?`).
- `syncTombstones`: lápides internas de exclusão (`collection`, `recordId`,
  `deletedAt`, `deviceId`). Não aparecem no snapshot.

O esquema 5 do SQLCipher adiciona `device_sync_settings`, `device_sync_runs` e a
coluna `user_id` em `ai_conversations`. A migração valida integridade e snapshot
antes de ativar a cópia, como nas versões anteriores.

#### Permissões

Objeto normalizado:

```json
{
  "modules": {
    "overview": true, "accounts": true, "transactions": true, "cards": true,
    "budgets": true, "investments": true, "portfolio": true, "goals": true,
    "simulations": true, "reports": true, "imports": false,
    "openFinance": false, "ai": true, "family": true, "sync": false
  },
  "readOnly": false,
  "manageUsers": false,
  "viewAggregates": true,
  "exportData": true,
  "manageIntegrations": false
}
```

- `owner`: todos os módulos e permissões, sempre.
- `adult`: todos os módulos financeiros; `imports`, `openFinance` e `sync`
  desligados por padrão; pode ser ajustado pelo proprietário.
- `dependent`: somente leitura, sem agregados de terceiros, sem IA, relatórios,
  importações, investimentos, Open Finance ou sincronização por padrão.
- É obrigatório manter ao menos um perfil `owner` ativo.
- Perfis sem usuários cadastrados (modo legado) continuam tendo acesso total.

#### Privacidade no snapshot

Quando há perfis, cada snapshot é calculado sobre uma cópia redigida do
documento. Módulos desligados esvaziam as coleções correspondentes; recursos
`private` de outros integrantes não entram em listas nem em totais; recursos
`aggregate` de outros integrantes entram apenas em `privacy.aggregate` (quando o
perfil pode ver agregados); `shared` e `joint` aparecem com detalhes. `privacy`
inclui perfil ativo, módulos, permissões e contagens de registros ocultos.

### Contrato Rust / frontend

#### Sessão e perfis

- `family_profiles()` → array de perfis públicos
  (`{id, name, role, memberId, active, hasPin}`), sem hashes.
- `unlock` / `create`: quando existem perfis, `unlock` retorna
  `{profilesRequired: true, familyName, profiles}` sem dados financeiros.
- `family_select_user({ userId, pin? })` → valida perfil ativo e PIN (se houver),
  registra a sessão em memória e retorna o snapshot do perfil. Erros: perfil
  inexistente/desativado, PIN ausente/incorreto.
- `family_logout()` → encerra a sessão do perfil sem bloquear o cofre.
- `execute({ action })` → executa com o perfil ativo; se existirem perfis e nenhum
  estiver ativo, retorna erro pedindo seleção. O bloqueio do cofre e a restauração
  de backup encerram a sessão.
- `users` são criados/editados via `execute({type:"put", collection:"users", item})`
  (campo `pin` opcional em texto apenas na entrada; `clearPin: true` remove o PIN).
  Exige `manageUsers` (ou modo legado). `members` também exige `manageUsers`.

#### Ações de leitura (não gravam documento nem auditoria)

- `{ type: "expense_split_preview", parameters: { expenseId?, amount?, method,
  memberIds?, splits? } }` → snapshot + `expenseSplitPreview`
  (`{amount, method, splits:[{memberId, amount, shareBps, income?}], incomeFrom,
  incomeTo, incomes, warnings}`). `method`: `equal`, `proportional_income`
  (renda dos últimos 90 dias) ou `custom`. Exige módulo `transactions`.
- `{ type: "monte_carlo", parameters: { initialAmount, monthlyContribution,
  months, annualReturnBps, annualVolatilityBps, simulations, seed,
  targetAmount? } }` → snapshot + `monteCarlo`.
- `{ type: "retirement_plan", parameters: { currentAge, retirementAge,
  lifeExpectancy, currentAmount, monthlyContribution, monthlyExpense,
  otherIncome, annualReturnBps, retirementReturnBps, annualInflationBps } }` →
  snapshot + `retirement`.
- `{ type: "real_estate_plan", parameters: { propertyPrice, downPayment,
  financingMonths, financingAnnualRateBps, system, monthlyRent,
  annualInflationBps, annualInvestmentReturnBps, annualAppreciationBps,
  annualRentAdjustmentBps, upfrontCostsBps, ownershipAnnualCostsBps,
  sellingCostsBps, horizonMonths } }` → snapshot + `realEstate`.
  As três últimas exigem módulo `simulations`. Parâmetros e padrões estão
  documentados no código (`src-tauri/src/domain/planning_advanced.rs`).

Formato resumido das respostas:

- `monteCarlo`: `parameters`, `successBps`, `successCount`,
  `shortfallProbabilityBps`, `medianShortfall`, `percentiles` (p5..p95),
  `meanFinal`, `minFinal`, `maxFinal`, `yearly[{year, month, p10, p50, p90}]`,
  `assumptions`, `limitations`. Valores em reais de hoje; retornos mensais
  independentes com distribuição normal; volatilidade mensal = anual / √12;
  percentis por posto mais próximo.
- `retirement`: `parameters`, `monthsToRetirement`, `monthsInRetirement`,
  `monthlyWithdrawalToday`, `targetToday`, `targetNominal`, `projectedToday`,
  `projectedNominal`, `gapToday`, `surplusToday`, `requiredMonthlyContribution`,
  `fundedRatioBps`, `initialWithdrawalRateBps`, `totalContributions`,
  `lastsThroughLifeExpectancy`, `depletionMonths`, `depletionAge`,
  `yearly[{age, year, phase, balanceReal, balanceNominal, depleted}]`,
  `assumptions`, `limitations`.
- `realEstate`: `parameters`, `financing{system, financedAmount,
  monthlyPaymentFirst, monthlyPaymentLast, totalPaid, totalInterest,
  totalAmortized, upfrontCosts, loanToValueBps}`, `buyNetWorthToday`,
  `rentNetWorthToday`, `differenceToday`, `betterOption`, `breakevenMonth`,
  `breakevenYear`, `totalRentPaidToday`, `totalOwnershipCostsToday`,
  `totalUpfrontCosts`, `yearly[{month, year, buyNetWorth, rentNetWorth,
  difference, propertyValue, debtBalance}]`, `assumptions`, `limitations`.

#### Campos adicionados ao snapshot

- `privacy` (sempre presente; no modo legado `legacy: true`, sem restrições).
- `users` (sem `pinHash`), `goalContributions`, `goalContributionSummary`
  (`goalId -> {total, byMember, count, lastDate}`).
- `expenseSplit`: `{members[{memberId, name, paid, share, balance}],
  unassignedPaid, unassignedShare, totalExpense, splitExpense, unsplitExpense,
  months: { "YYYY-MM": { ...mesma forma } }}`.
- `syncTombstones` nunca é exposto.

#### Sincronização entre dispositivos

Comandos Tauri:

- `device_sync_overview()` → `{configured, deviceId, deviceName, folderPath,
  lastSyncAt, peers[{fileName, deviceId, deviceName, exportedAt}],
  runs[últimas 20], lastReport}`. Exige módulo `sync`.
- `device_sync_configure({ deviceName, folderPath })` → valida a pasta (existe e
  permite escrita; vazio desliga a pasta) e retorna o overview. Exige
  `manageIntegrations`.
- `device_sync_pick_folder()` → abre seletor de pasta nativo (retorna caminho ou
  `null`).
- `device_sync_now({ passphrase })` → sincroniza pela pasta configurada: lê os
  pacotes dos pares, faz merge, valida, grava o documento e o próprio pacote
  mesclado. Exige `manageIntegrations`. Senha mínima de 8 caracteres.
- `device_sync_export({ passphrase })` → salva pacote criptografado em arquivo
  escolhido; retorna `{cancelled: false, ...overview}` ou `{cancelled: true}`.
- `device_sync_import({ passphrase })` → importa pacote de arquivo escolhido e
  faz merge; mesma resposta.

Formato do pacote (JSON):

```json
{
  "format": "patrimonio-sync", "version": 1,
  "deviceId": "uuid", "deviceName": "Notebook", "exportedAt": "UTC ISO-8601",
  "kdf": { "alg": "argon2id", "mKib": 65536, "t": 3, "p": 1, "saltHex": "..." },
  "nonceHex": "...", "ciphertextHex": "..."
}
```

O texto cifrado contém `{version, deviceId, deviceName, exportedAt, document}`.
O AAD autentica os metadados do envelope. Nenhuma senha é gravada em tabela,
log ou auditoria.

Regras de merge (`device_sync::merge_documents`):

- Coleções são unidas por `id` (ou pelo JSON canônico quando não há `id`).
- Mesmo `id` com conteúdo diferente: vence o maior `updatedAt`; empate (inclusive
  ambos sem `updatedAt`) é resolvido pelo maior JSON canônico, garantindo
  convergência. Toda divergência entra em `conflicts` com vencedor e motivo.
- Exclusões geram tombstones (`syncTombstones`) aplicados quando `deletedAt` é
  posterior ao `updatedAt` do registro; tombstone mais recente vence.
- Registros criados por operações (importações, aportes, conciliações, etc.)
  possuem IDs próprios e são adicionados. Se o merge produzir um documento
  inválido para o domínio, nada é gravado e o erro é informado.
- O relatório traz `added`, `updated`, `deleted`, `conflictCount`, `conflicts`
  e contagens por coleção.

Limitações conhecidas: não há servidor de sincronização nem resolução
tridirecional; edições concorrentes no mesmo registro usam LWW/desempate;
exclusões feitas antes da atualização para 0.6.0 não têm tombstone; registros
alterados por operações derivadas que não gravam `updatedAt` podem ser resolvidos
pelo desempate canônico; a pasta compartilhada é apenas transporte de arquivos.
