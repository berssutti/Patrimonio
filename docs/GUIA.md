# Guia de uso

[Primeiro acesso](#primeiro-acesso) · [Finanças e simuladores](#finanças-e-simuladores) · [Família](#família-e-perfis) · [Espaços e sincronização](#espaços-e-sincronização)

Para configurar serviços externos, veja [Integrações](INTEGRACOES.md). Antes de importar ou sincronizar dados, [confira seu backup](BACKUP.md).

## Primeiro acesso

1. Abra o executável Linux ou instale o pacote Debian. A interface depende do GTK 3,
   WebKitGTK 4.1 e OpenSSL 3. Para salvar e selecionar arquivos, mantenha o portal
   de arquivos do ambiente gráfico disponível.
2. Escolha o nome da família e uma senha de pelo menos 10 caracteres. Cada perfil
   do sistema operacional tem um espaço ativo.
3. Em **Configurações**, gere uma chave de recuperação opcional. Guarde a chave
   fora do computador e faça um backup depois de gerá-la. Quem possui a chave
   consegue abrir os dados.
4. Cadastre os integrantes e contas. Use como saldo inicial o valor anterior à
   primeira movimentação registrada. Informe apenas o dinheiro disponível na
   conta quando as posições de investimento forem cadastradas separadamente.
5. Em **Importações**, selecione uma conta e abra o OFX, CSV ou XLSX. Use CSV
   ou XLSX com cabeçalho na primeira linha e valores negativos para despesas
   (no XLSX, escolha a planilha quando houver mais de uma). Mapeie data,
   descrição e valor. Confirme a prévia — linhas com data/valor inválidos são
   mostradas com o número da linha e ignoradas — e confira o saldo com o
   extrato. Revise as sugestões de categorização e aplique somente as que
   fizerem sentido.
6. Para cartões, crie uma conta do tipo **Cartão de crédito** e vincule o cartão.
   Registre a compra e o número de parcelas na tela de cartões. Registre o
   pagamento escolhendo a fatura e a conta de origem.
7. Em **Recorrências**, confirme a geração de cada lançamento. Em **Investimentos**,
   cadastre o valor total ou o código, quantidade e preço na moeda do instrumento.
   Em **Patrimônio**, consulte a composição por data e cadastre bens e dívidas.
8. Em **Objetivos**, cadastre metas, prazo, responsável, visibilidade e aportes
   planejados; distribua recursos entre metas sem duplicá-los. Em **Orçamento**,
   acompanhe o planejado e o realizado por mês e categoria.
9. Em **Simulações**, compare premissas de retorno e inflação, use a seção
   **Planejamento avançado** para Monte Carlo, aposentadoria e imobiliário e
   a seção **Simuladores específicos** para dívida, fluxo de caixa com
   choques, carreira, Monte Carlos com desemprego/retiradas, cenários salvos
   e vínculos empregatícios. Simular não grava nada; “Salvar cenário” é a
   única gravação e não aplica efeitos aos seus dados.
10. Em **Relatórios**, veja a revisão mensal e exporte movimentações filtradas
    (quando o perfil tem permissão de exportação).

## Finanças e simuladores

[Extratos e posições](#importação-de-extratos-e-posições) · [Contas](#contas-com-múltiplos-titulares-e-financiamentos) · [Objetivos](#objetivos-e-moedas) · [Investimentos](#análise-de-investimentos) · [Planejamento](#planejamento-avançado)

### Diagnóstico financeiro e painel

A **Visão geral** mostra os sete indicadores com variação em relação ao mês
anterior — patrimônio líquido, investimentos, saldo disponível, receitas,
despesas, economia e taxa de poupança — calculados no backend
(`dashboardMetrics` no snapshot, em centavos BRL, com percentuais
arredondados a 0,1 ponto e a variação da taxa em pontos percentuais
explícitos). Quando não há mês anterior comparável, a variação aparece como
indisponível, nunca como zero presumido.

O card **Diagnóstico financeiro** (`src/features/Diagnosis.tsx`) resume sete
dimensões determinísticas calculadas no Rust sobre a visão redigida do perfil
ativo: liquidez e reserva de emergência (meses de despesas médias),
endividamento (dívidas + faturas e parcelas de 12 meses sobre a renda anual),
diversificação (HHI por classe e por emissor), capacidade de poupança (média
de 3 meses), aposentadoria (planejador quando há premissas; senão o progresso
do objetivo marcado) e compra de imóvel (aporte planejado × necessário do
objetivo marcado). Cada dimensão retorna status
`good`/`attention`/`critical`/`no_data`, valor, unidade, limiar usado,
explicação e critério; sem dados suficientes o status é `no_data`.

Os limiares são configuráveis em **Configurações → Limiares do diagnóstico**
(padrões: liquidez 3/1 mês; reserva 6/3 meses; endividamento 20%/40% e
parcelas 15%/30%; HHI 2500/5000; poupança 20%/5%; aposentadoria financiada
80%/50%; imóvel 100%/70%). Apenas o proprietário ou perfil com permissão de
**gerenciar a família** (`manageUsers`) pode alterá-los — a autorização é
aplicada no backend, e o registro bruto não é entregue aos demais perfis (os
limiares efetivos seguem visíveis em cada dimensão). Objetivos ganharam o
campo **Tipo do objetivo** (`goalKind`: reserva de emergência, compra de
imóvel, aposentadoria ou outro) para vincular o diagnóstico.

**Próximos vencimentos** agora reúne despesas planejadas, parcelas futuras,
faturas em aberto, recorrências projetadas e dívidas com data de vencimento
(campo novo no passivo, em Patrimônio). O painel também exibe a distribuição
dos investimentos por classe e alertas (diagnóstico, orçamento excedido,
metas em atenção, faturas abertas e falha da última sincronização entre
dispositivos).

### Importação de extratos e posições

Em **Importações**, escolha a conta e teste com um [CSV](../tests/extratos/banco-a.csv), um [OFX](../tests/extratos/banco-b.ofx) ou uma [planilha XLSX](../tests/fixtures/extrato.xlsx). Para montar um CSV simples:

```csv
Data;Descrição;Valor
05/03/2025;Salário;3000,00
06/03/2025;Mercado;-120,50
```

Confira as colunas na prévia. Com saldo inicial zero, essas duas linhas devem resultar em R$ 2.879,50. Se o saldo inicial já incluir o salário, ajuste a data de corte para evitar dupla contagem. Revise os possíveis pares de transferência e estorno antes de confirmar a conciliação.

Para importar **posições de investimento**, use o [modelo CSV de posições](posicoes-exemplo.csv). Substitua `Corretora` e `Ana` pelo nome exato ou ID da conta e do titular cadastrados. Informe `amount` para o valor total ou `quantity` e `price` para quantidade e preço. Confira a moeda e a data de avaliação. Cadastre câmbio para consolidar posições estrangeiras.

#### Planilhas e estabelecimentos conhecidos

Em **Importações**, além de OFX e CSV, você pode abrir um arquivo **`.xlsx`**
(caixa da extensão ignorada): o aplicativo lista as planilhas do arquivo e
lê a escolhida (a primeira, se você não trocar) como linhas de texto, usando
**exatamente o mesmo fluxo** de mapeamento, prévia, deduplicação,
conciliação, importação e reversão dos demais formatos.

Formato esperado: primeira linha é o **cabeçalho**; depois, mapeie as colunas
de **data**, **descrição** e **valor** (valores negativos = despesas, como no
CSV; datas em `AAAA-MM-DD`, `DD/MM/AAAA` ou células de data da planilha).
Colunas extras (observação, identificador etc.) são ignoradas. Limites
rígidos, aplicados antes de qualquer gravação: arquivo de até **20 MiB** e
planilha de até **50.000 linhas**. Arquivos `.xlsm` (macros), `.xls` antigos,
protegidos por senha ou corrompidos são recusados com mensagem clara e **nada
é alterado no cofre**. Somente os **valores** das células são lidos: fórmulas
não são recalculadas nem macros executadas (se a última gravação no Excel não
calculou o valor, a célula volta vazia e a linha aparece como erro na
prévia). Um XLSX bem-formado produz o mesmo resultado do CSV equivalente.

A categorização ganhou uma terceira camada determinística, os
**estabelecimentos conhecidos** (seção homônima em **Importações**): um nome
e apelidos associados a uma categoria e um tipo (despesa/receita). O
casamento ignora caixa, acentos, pontuação, CNPJ e números longos de pedido.
A ordem das sugestões é **regra do usuário → histórico confirmado →
estabelecimento conhecido → IA → revisão manual**, e cada sugestão volta
identificada pela origem (`source: "merchant"` para estabelecimentos).
**Nada é aplicado automaticamente**: ao confirmar uma categoria em
**Sugestões de categorização**, o botão **“Lembrar estabelecimento”** grava a
descrição como estabelecimento para as próximas sugestões. Estabelecimentos
são um recurso da família ligado ao módulo de importações (perfis sem o
módulo não os veem nem os alteram, e eles não vazam para as ferramentas de
IA), sincronizam por registro como as demais coleções e estão no backup.

### Contas com múltiplos titulares e financiamentos

**Titulares**: no formulário de conta, marque todos os integrantes em
**Titulares** (caixas de seleção). A conta passa a ser deles em conjunto:
uma conta **privada** com dois titulares é visível e gerenciável por
qualquer um dos dois — e invisível para os demais integrantes; contas
compartilhadas e conjuntas seguem as regras anteriores. Contas antigas,
com um titular só, continuam funcionando sem nenhuma conversão.
Integrantes marcados numa conta não podem ser excluídos enquanto a conta
os referenciar.

Nas transações em conta com vários titulares, informe **Quem pagou**:
é essa pessoa a quem a despesa é atribuída na divisão de despesas. Sem
essa informação, a despesa fica **não atribuída** (não é presumido quem
pagou). Em conta de titular único, nada muda: sem “Quem pagou”, vale o
titular da conta.

**Financiamento/empréstimo**: crie a dívida como uma **conta do tipo
“Financiamento / empréstimo”** e informe valor principal, taxa anual
(% ao ano), prazo em meses, sistema PRICE ou SAC, data de início e dia
de vencimento. O aplicativo calcula o saldo devedor por data e o
cronograma completo de parcelas (a primeira vence no dia escolhido
seguinte à data de início). Sem cotação cambial para a moeda do
financiamento, o equivalente em reais fica indisponível nos totais.
Na lista de Contas e em Patrimônio você vê o saldo devedor, a próxima
parcela e o cronograma parcela a parcela. O devedor entra nos passivos
do patrimônio, **sem** contar como caixa, e as próximas parcelas aparecem
em “Próximos vencimentos”.

Se você já cadastrava essa dívida manualmente em Patrimônio, vincule o
passivo à conta do financiamento no campo **Passivo manual vinculado**:
a partir daí vale só o saldo devedor calculado e o registro manual sai
dos totais — a dívida nunca é contada duas vezes. Para excluir o
financiamento ou o passivo, primeiro desvincule um do outro editando a
conta. Depois da última parcela, o saldo fica zero; desvincule/exclua o
passivo manual antigo para ele não voltar a contar. Pagamentos reais
das parcelas continuam sendo lançados como despesas/transferências nas
suas contas comuns — a conta do financiamento não aceita movimentações,
e o cronograma assume o pagamento em dia de cada parcela prevista.

### Tags

**Tags**: em **Categorias**, a seção **Tags** cria, edita e remove rótulos
(nome único de 1–40 caracteres, cor opcional em `#RRGGBB`) da família. Ao
lançar ou editar uma transação, marque as tags no campo **Tags**; a lista de
**Transações** mostra os nomes e aceita filtrar por tag, **Relatórios**
filtra por tag (e a exportação CSV ganha a coluna **Tags**), e a ferramenta
de IA `get_recent_transactions` aceita `tagId`/`tagIds` sobre a visão
redigida do perfil. Tag em uso em lançamentos **não pode ser excluída**:
remova-a dos lançamentos antes (o erro é claro e nada é apagado
silenciosamente). Tags vivem no módulo de transações: perfil sem o módulo
não as vê nem consegue marcá-las, e elas sincronizam entre dispositivos e
entram no backup como as demais coleções. Documentos antigos sem tags abrem
normalmente.

### Objetivos e moedas

Cada objetivo pode informar, além dos campos anteriores:

- **Tolerância a risco** (`riskTolerance`): `baixa`, `média` ou `alta`
  (aliases `low`/`medium`/`high`, `baixo`, `moderada`, `alto` etc. são
  normalizados). Padrão retrocompatível: `média`.
- **Liquidez necessária** (`liquidityNeed`): `imediata`, `curta`, `média`
  ou `longa`. Sem o campo, deriva do prazo (até 3 meses imediata, 12 curta,
  36 média, acima disso ou sem prazo longa).
- **Flexibilidade** (`flexibility`): `flexível` (padrão) ou `rígida` — meta
  rígida transforma em bloqueantes alguns desencontros de
  liquidez/risco que seriam só avisos.
- **Correção da meta** (`correctionIndex`): `none`, `ipca` ou `custom`
  com `customIndexBps` (pontos-base ao ano, obrigatório no modo custom).
  Objetivos antigos sem o campo e com premissa de inflação cadastrada
  corrigem por IPCA (comportamento anterior); sem premissa, sem correção.
  A correção usa a série de índice (`state["indexSeries"]`) anualizada entre o primeiro e o
  último ponto quando ela tem ao menos dois pontos em meses distintos;
  **sem série utilizável, aplica a premissa anual em bps** — a inflação
  cadastrada no objetivo para IPCA e `customIndexBps` para o modo
  personalizado. A saída explicita índice, taxa, fonte e data-base
  (`correction`), e o progresso passa a ser medido contra a meta
  corrigida até o prazo.
- **Moeda** (`currency`): qualquer código ISO 4217 de três letras
  (normalizado para maiúsculas; BRL é o padrão). A meta e o aporte
  planejado ficam na moeda do objetivo; as **alocações continuam em
  centavos BRL** e são convertidas pela cotação manual da data para
  progresso e projeção. Sem cotação, o progresso na moeda original fica
  **parcial** (`partial: true`, valores `null`) — nunca presumido.
- **Dono** (`ownerKind`): `member` (padrão) ou `family`.

A compatibilidade de cada investimento alocado mantém os critérios
atuais (liquidez × prazo, vencimento, moeda e risco × prazo) e soma:
tolerância a risco e liquidez necessária declaradas, concentração nas
alocações da meta, exposição cambial (incluindo ausência de cotação,
bloqueante), tributação estruturada quando presente (`taxRegime`/
`taxRateBps`; ausência não gera alerta) e, no nível da meta,
inflação acima do retorno esperado, rentabilidade anual necessária
plausível/implausível, premissa de correção usada e falta de cotação.
Cada motivo traz código, severidade e explicação na tela de Objetivos, e
o assistente pode explicá-lo com a ferramenta somente leitura
**`evaluate_goal_compatibility(goalId)`** (nível Pseudonimizado, exige o
módulo de objetivos), integrada a `get_goals` (que agora inclui `id`,
moeda, correção e o nível consolidado).

**Outras moedas**: contas, investimentos, bens, dívidas, objetivos
e cotações manuais em `rates` aceitam qualquer código ISO 4217 de três
letras (`validate_currency` generalizado; inválidos são rejeitados com
erro claro). A interface oferece a lista comum BRL/USD/EUR/GBP mais o
campo **“Outra moeda…”** para outro código, e as cotações de câmbio
continuam manuais em Investimentos. Sem cotação para uma moeda, os
totais são **parciais** (campo `partial`), como já ocorria com USD/EUR.

### Análise de investimentos

Em **Investimentos** e **Patrimônio**, a seção **Analíticos de
investimentos** (somente leitura, calculada no backend sobre a visão do
perfil ativo — não altera saldos, lançamentos nem auditoria) mostra
benchmarks, retorno real, risco, concentração, liquidez, calendário de
vencimentos e proventos. Cada indicador expõe valor, premissa/data-base e,
quando os dados não bastam, **indisponível com o motivo** — nunca um número
presumido. Perfis sem o módulo de investimentos não recebem a seção; sem o
módulo de transações, apenas os proventos ficam indisponíveis.

**Séries de índices**: cadastre pontos de CDI, IPCA ou outro índice
(**Séries de índices**, no fim da seção) informando nome/tipo, data e o
**nível do índice** (ex.: 100 em janeiro e 110 em dezembro = +10% no
período), ou importe um CSV (`name;date;value;kind;source`, até 50.000
linhas e 20 MiB, sem rede; mesmo nome+data atualiza o ponto). O retorno
acumulado do benchmark é `nível no fim ÷ nível na base − 1` (último ponto
em cada data), conferível à mão; a carteira e cada posição são comparadas
a CDI e IPCA no período desde a primeira avaliação, com o excesso sobre o
TWR. O **retorno real** deflaciona TWR/XIRR pelo IPCA da série quando ela
cobre o período ou, senão, pela **premissa manual de inflação** (% ao
ano) configurada ali mesmo — só proprietário ou perfil com gerenciar a
família pode salvá-la, e sem série nem premissa o retorno real fica
indisponível com explicação.

**Risco e concentração**: volatilidade anualizada e drawdown máximo vêm
da série mensal de retornos (valores de fim de mês ajustados pelos fluxos
de investimento do mês) e exigem no mínimo **12 observações mensais** —
abaixo disso, indisponível com a contagem atual. A concentração por
emissor, custodiante, classe e moeda traz HHI, top 1 e top 3 com alertas
quando os limiares configurados são excedidos (HHI do diagnóstico;
top 1 bom 30%/atenção 60% e top 3 bom 60%/atenção 80% por padrão, em
**Configurações → Limiares do diagnóstico**).

**Liquidez, vencimentos e proventos**: a liquidez classifica cada posição
pelos campos existentes `liquidity`/`maturity` (diária/imediata → imediata;
`d+N` ou “N dias”; vencimento/carência/baixa → no vencimento; sem ambos →
“Sem classificação”, fora do total) e o calendário agrupa vencimentos de
posições, dívidas com `dueDate` e parcelas de financiamento nos próximos
24 meses (mais “depois”). Proventos vêm somente de lançamentos já
registrados como provento, agregados por ativo/mês/ano; o yield sobre
custo usa custo médio × quantidade quando informados e fica indisponível
sem custo conhecido — nenhum rendimento é inventado. A IA ganhou a
ferramenta somente leitura `get_investment_analytics` sobre a mesma visão
redigida. As séries sincronizam entre dispositivos e entram no backup
como as demais coleções; documentos antigos sem a coleção abrem
normalmente.

### Tributação, geografia e sobreposição nos investimentos

Cada investimento pode informar a tributação estruturada (**Regime de
tributação**: desconhecido, isento ou tributável, com alíquota de
referência em % e observações), a **exposição geográfica** (país/região) e
a **classe** pela taxonomia sugerida (renda fixa pública/privada, ações
BR, FIIs, ETFs BR/internacionais, previdência, cripto, imóveis, outros),
com a opção **Outro** para texto livre. Posições antigas sem esses
campos continuam abrindo: a tributação vale como **desconhecida** (nunca
se presume isenção) e a geografia cai no grupo explícito “Não
informado”. A compatibilidade de objetivos consome o mesmo regime
efetivo (desconhecido gera alerta; tributável com alíquota avisa que o
líquido tende a ser menor).

A seção **Tributação e rentabilidade líquida (estimativa)** dos
analíticos estima o retorno líquido por posição e o consolidado
rotulados como **estimativa** — imposto simplificado só sobre ganho
positivo (`ganho × alíquota`, arredondado ao centavo), sem crédito sobre
prejuízo, ignorando come-cotas, carência, taxas e a legislação vigente;
não é cálculo fiscal nem valor garantido. Regime desconhecido ou
tributável sem alíquota deixa o líquido indisponível **com alerta**,
por posição e no consolidado. Cada posição mostra a **data e a origem
da última atualização** (avaliações registram `source` e momento do
registro; avaliações antigas sem esses dados aparecem como “não
informada”), e o campo **Origem da atualização** do formulário de
movimentação grava a origem da nova avaliação.

A **exposição geográfica** aparece como dimensão de concentração nos
analíticos, na distribuição de Patrimônio e no grupo “Investimentos por
geografia” do dashboard (`investmentDistributionByGeography` no
snapshot).

**Composições e look-through**: cadastre (manual ou CSV, sem rede) a
composição de fundos/ETFs que você detém — ex.: WRLD11, VT, AVUV, AVDV
— em **Composições de fundos (look-through)** nos analíticos. Cada
composição é `{symbol, asOf, source, holdings[]}` com pesos em bps
(soma ≤ 100%: o restante é parcela não detalhada). Manual: uma linha
por ativo `ticker;nome;peso%;país;moeda;setor`. CSV:
`symbol;asOf;source;ticker;name;weightBps;country;currency;sector`
(mesmo símbolo+data atualiza). A seção **Análise de sobreposição
(look-through)** soma ponderadamente as posições pelas composições mais
recentes de cada símbolo: maiores exposições econômicas, exposição por
país/moeda/setor, **sobreposição entre fundos** (Σ dos mínimos dos
pesos por ativo comum) e **diversificação efetiva** (HHI e número
efetivo de ativos sobre a parcela coberta), sempre com data-base e
origem de cada composição e as limitações do método. Posição sem
composição fica fora da parcela coberta, quantificada à parte; sem
nenhuma composição aplicável, a seção mostra **indisponível com o
motivo** — nunca um número presumido. As composições vivem no módulo
de investimentos, sincronizam entre dispositivos, entram no backup e na
ferramenta somente leitura `get_investment_analytics`.

### Planejamento avançado

A seção **Planejamento avançado** aparece abaixo dos cenários em **Simulações**.
Nada é gravado: alterar parâmetros não mexe em contas, metas nem auditoria.

- **Monte Carlo**: entradas em reais de hoje (capital inicial, aporte mensal,
  prazo, retorno real anual esperado, volatilidade real anual, número de
  simulações, semente e meta opcional). Retornos mensais independentes com
  distribuição normal; volatilidade mensal = anual ÷ √12; percentis por posto mais
  próximo. Mostra probabilidade de atingir a meta, percentis (p5–p95), média,
  mínimo/máximo e série anual p10/p50/p90. Com volatilidade zero o resultado é
  determinístico e coincide com juros compostos mensais com aporte ao fim do mês.
- **Aposentadoria**: idade atual, idade de aposentadoria, expectativa de vida,
  patrimônio atual, aporte mensal, gasto mensal desejado, renda mensal na
  aposentadoria (INSS/previdência), retorno real na acumulação e na aposentadoria
  e inflação (apenas para valores nominais). Calcula o patrimônio necessário hoje
  e nominal, o projetado, lacuna/superávit, aporte mensal necessário, taxa de
  financiamento, taxa inicial de retirada, se os recursos duram até o fim e em que
  idade acabam.
- **Imobiliário**: preço do imóvel, entrada, prazo e juros nominais do
  financiamento, sistema PRICE ou SAC, aluguel mensal, inflação, retorno nominal
  do investimento alternativo, valorização do imóvel, reajuste do aluguel, custos
  iniciais, custos anuais de propriedade, custos de venda e horizonte. Compara o
  patrimônio final comprando x alugando em reais de hoje, mostra o mês/ano de
  equilíbrio, o resumo do financiamento e a série anual.
- Todas as taxas e premissas são informadas por você; os resultados são
  estimativas educacionais, não previsões de mercado, e não consideram impostos
  ou custos não informados.

### Cenários e vínculos empregatícios

Em **Simulações → Simuladores específicos**, compare o custo de antecipar parcelas de uma dívida, o impacto de perder renda, duas propostas de emprego ou a chance de o patrimônio durar até o fim da aposentadoria. Os valores sugeridos usam as informações disponíveis ao perfil ativo. Revise as premissas antes de comparar resultados.

- **Dívida:** compare o cronograma original com amortizações extras mensais, anuais ou pontuais. Confira a redução de prazo e os juros economizados.
- **Fluxo de caixa:** combine salário, despesas, filhos, desemprego, câmbio e oscilações de mercado. Compare a projeção com a trajetória sem esses eventos.
- **Carreira:** inclua jornada, benefícios, deslocamento, reajustes e previdência. Cadastre o vínculo do integrante na aba **Vínculos empregatícios** se tiver acesso ao módulo Família.
- **Monte Carlo:** inclua a possibilidade de desemprego na acumulação ou simule retiradas na aposentadoria. Repita a semente para comparar cenários com a mesma sequência de sorteios.

**Salvar cenário** registra nome, premissas e resumo sem alterar lançamentos ou metas. Cenários dos simuladores específicos podem ser recarregados e recalculados. Para os clássicos, aposentadoria e imóveis, consulte o resumo e reabra os parâmetros na seção correspondente.

## Família e perfis

### Perfis, permissões e privacidade

1. Abra **Família > Perfis**. No modo legado (sem perfis) todos têm acesso total;
   crie o primeiro perfil proprietário, com PIN opcional e integrante vinculado.
   A partir daí, o aplicativo pede a escolha do perfil após cada desbloqueio.
2. O proprietário cria e edita perfis, redefine PINs, ativa/desativa perfis e
   escolhe os módulos de cada um. Sempre deve existir ao menos um proprietário
   ativo. Adultos e dependentes não gerenciam perfis nem integrantes.
3. Permissões padrão: **proprietário** tem tudo; **adulto** tem os módulos
   financeiros, sem importações, Open Finance e sincronização por padrão;
   **dependente** é somente leitura, sem agregados de terceiros, IA, relatórios,
   investimentos, importações, Open Finance ou sincronização.
4. Módulos desligados somem da navegação e são recusados no backend. Perfis
   somente leitura não veem o botão de novo registro; backup, restauração e
   credenciais ficam restritos a quem gerencia perfis.
5. Ao criar ou editar uma conta, investimento, objetivo, orçamento, bem, cartão
   ou recorrência, escolha a visibilidade no formulário (o padrão legado é
   `joint`). Transações herdam a visibilidade da conta. Uma conta `private` de
   outro integrante
   não aparece em lugar algum; uma conta `aggregate` aparece apenas como total no
   card "Outros integrantes (agregado)" da Visão geral; `shared` mostra detalhes
   sem permitir edição; `joint` permite gerenciamento conjunto.
6. **Trocar perfil** (no cabeçalho ou em Família) encerra a sessão do perfil sem
   fechar o cofre. **Bloquear espaço** encerra a sessão e bloqueia o cofre.
7. O PIN do perfil é uma barreira de interface e de sessão; a senha mestra
   continua abrindo o cofre inteiro. Perfis não oferecem isolamento criptográfico
   por integrante nesta versão.

### Família: objetivos compartilhados e divisão de despesas

- **Objetivos compartilhados**: na tela Família, cada objetivo mostra o responsável,
  a visibilidade (privado, agregado, compartilhado ou conjunto), o total de aportes
  e o valor por integrante. Registre aportes com objetivo, integrante, valor, data
  e observação; o resumo aparece em `goalContributionSummary`. Aportes podem ser
  feitos por qualquer perfil com o módulo Objetivos em objetivos visíveis.
- **Divisão de despesas**: o resumo mensal mostra, por integrante, quanto foi pago,
  qual é a parte de cada um e o saldo (positivo a receber, negativo a pagar), além
  de despesas não rateadas e não atribuídas. Para dividir uma despesa realizada em
  conta BRL, escolha a despesa, o método (igual, proporcional à renda dos últimos
  90 dias ou personalizado), os participantes, calcule a prévia pelo motor e
  aplique. A soma das partes precisa ser igual ao valor da despesa. Despesas em
  outras moedas, planejadas ou canceladas não são rateadas; estornos não entram no
  rateio e acertos entre integrantes não geram transferências automaticamente.
- O relatório e a prévia respeitam a visibilidade das contas e transações do
  perfil ativo.

### Família avançada: dependentes, sucessão, educação e perda de renda

Em **Família**, os integrantes agora podem informar **Relacionamento** (texto
livre, ex.: filho(a), cônjuge), **Data de nascimento**, se são
**Dependente** e quem são seus **Responsáveis** (`guardianIds`, sem si
mesmo e sem ciclos — validado no backend). Integrantes antigos sem os
campos continuam abrindo (o snapshot exibe os padrões, sem regravar o
documento). Integrante referenciado como responsável, beneficiário ou em
qualquer vínculo **não pode ser excluído** enquanto a referência existir.
A renda declarada continua vindo dos **vínculos empregatícios**
(`employmentProfiles`), com fallback para a renda derivada dos
lançamentos, como nos demais simuladores.

O **Planejamento sucessório básico** (coleção `successionPlans`, módulo
**Família** com visibilidade por registro) guarda notas, a distribuição de
investimentos, bens e contas por beneficiário em percentuais validados —
cada percentual até 100% e **a soma por ativo também até 100%** (o resto é
parcela não distribuída) — e seguros/previdência com beneficiário,
percentual, cobertura e prêmio em centavos. O resumo consolidado
(`successionSummary`) é calculado no snapshot por beneficiário, por ativo
(valor estimado em reais quando houver cotação; sem cotação fica
quantificado à parte) e por seguro. **Não é orientação jurídica nem
testamento** — o aviso aparece na tela e no resumo.

**Educação e filhos** (`educationPlans`, também no módulo Família)
cadastra filho/integrante, instituição, início/fim, custo mensal em
reais de hoje, reajuste anual (%), retorno real anual opcional e vínculo
opcional a um objetivo. A projeção no snapshot (`projection`/
`educationSummary`) soma as mensalidades já reajustadas a cada aniversário
em reais de hoje e calcula o aporte mensal necessário constante nesse
poder de compra — com **retorno real de 0%** quando não informado (vale
`ceil(total ÷ meses)`), ou com o retorno informado — além do impacto no
objetivo vinculado (planejado × necessário) e do peso no gasto mensal
médio. Projetar não altera metas, orçamento nem saldos.

A **simulação de perda de renda de um integrante** (`simulate_income_loss`
→ `incomeLossSimulation`, somente leitura, módulo **Simulações**) está na
tela Família e na aba **Perda de renda** de Simulações, com o mesmo
componente. Usa a renda do integrante (vínculo ou lançamentos de 90 dias),
a renda/despesa da casa visíveis, a despesa atribuída/parcela na divisão
apenas como informação, e a reserva de emergência (objetivo de reserva ou
recursos líquidos, como no diagnóstico). Mostra a falta mensal, os
**meses completos cobertos pela reserva**, se ela dura a janela simulada
e, por objetivo visível, projeção base × cenário, atraso estimado em
meses e o aporte necessário depois da perda — sempre com premissas e
limitações explícitas, sem gravar documento nem auditoria. Sem o módulo
Simulações, a tela mostra indisponibilidade e o backend recusa a ação.

Limites: o resumo sucessório usa os valores atuais visíveis (sem
inventar cotação) e não modela partilha legal, herdeiros, impostos ou
documentos; a projeção de educação é determinística e não prevê bolsas
nem reajustes reais futuros; a perda de renda assume as demais rendas e
despesas constantes (salvo a redução informada), sem benefícios
trabalhistas além da reposição informada.

## Espaços e sincronização

### Múltiplos espaços financeiros

Você pode manter **vários espaços financeiros** no mesmo computador — por
exemplo, um para a família e outro para um negócio — cada um com seu próprio
banco criptografado, senha mestra, chave de recuperação, perfis, configurações
de IA e de sincronização entre dispositivos. Só um espaço fica aberto por vez:
ao trocar, o anterior é bloqueado e a sessão (perfil ativo, chaves de IA em
memória, aprovações pendentes e token do gateway Open Finance) é encerrada
antes de abrir o próximo.

- **Onde gerenciar:** na tela de bloqueio, logo acima da senha, há o seletor
  **Espaço financeiro** e o botão **Gerenciar espaços**; com o espaço aberto,
  use o botão **Espaço: …** no cabeçalho (ou **Configurações → Dados e backup →
  Gerenciar espaços financeiros**). O gerenciador cria, abre/troca, renomeia,
  exporta/importa backup e exclui espaços.
- **Criar:** nome (1–80 caracteres) + senha mestra de pelo menos 10 caracteres,
  independentes por espaço. O primeiro acesso continua criando o primeiro
  espaço como antes.
- **Renomear:** muda só o rótulo do seletor; o nome da família dentro dos dados
  não é alterado.
- **Excluir (irreversível):** exige digitar o **nome exato do espaço** e a
  **senha mestra dele**, conferidos no backend; senha ou confirmação erradas
  não apagam nada. A tela recomenda exportar um backup antes — sem backup, a
  exclusão **não tem volta**. Arquivos do espaço são removidos por completo.
- **Backup por espaço:** exportar gera o `.patrimonio` daquele espaço (exige a
  senha dele ao restaurar); importar um backup cria um **espaço novo**, sem
  sobrescrever nenhum existente, e o deixa selecionado e bloqueado.
- **Migração automática:** quem já tinha um espaço único continua com os
  mesmos dados, banco, chave e senha — ele vira o primeiro item do índice na
  primeira abertura da versão nova, sem nenhuma ação manual.

Limites conhecidos: um espaço aberto por vez (trocar bloqueia o atual);
exclusão é definitiva e não há lixeira; chaves de API salvas no cofre do
sistema operacional continuam valendo entre espaços (são do dispositivo, não
do espaço) — só a cópia em memória da sessão é limpa ao trocar/bloquear.
Os metadados dos espaços (nomes e datas) ficam em texto claro no arquivo
`spaces.json` da pasta de dados local; todo o conteúdo financeiro continua
cifrado no banco de cada espaço.

### Sincronização entre dispositivos (opcional)

1. Em **Sincronização**, escolha o nome deste dispositivo e uma pasta de
   sincronização (por exemplo, uma pasta do Syncthing, OneDrive, iCloud Drive ou
   Nextcloud compartilhada entre os computadores). A pasta precisa existir e
   permitir escrita. Salve a configuração.
2. Defina uma **senha de sincronização** com pelo menos 8 caracteres. Ela protege
   os pacotes e é diferente da senha mestra; não é armazenada no aplicativo, no
   banco, nos logs nem no backup. Você a digita a cada sincronização.
3. **Sincronizar agora** lê os pacotes dos outros dispositivos na pasta, mescla os
   dados, grava o resultado no cofre e publica o pacote deste dispositivo com o
   estado já mesclado. Sem outros dispositivos na pasta, apenas publica o pacote.
4. **Exportar pacote…** e **Importar pacote…** fazem a mesma troca por um arquivo
   escolhido manualmente, sem depender de pasta compartilhada.
5. Cada dispositivo tem um identificador próprio; os pacotes carregam nome do
   dispositivo e data de exportação. O envelope é autenticado (AAD com os
   metadados) e o arquivo é limitado a 256 MiB.
6. Regras de mesclagem: registros são unidos por `id`; divergências no mesmo
   registro usam o maior `updatedAt` (last-writer-wins) e, em empate ou ausência
   de `updatedAt`, o maior JSON canônico — garantindo que os dois dispositivos
   convirjam. Toda divergência aparece em **Conflitos** com vencedor e motivo.
   Exclusões geram tombstones (`syncTombstones`) aplicados quando posteriores ao
   `updatedAt` do registro. O histórico mostra as últimas 20 execuções.
7. Se o merge produzir um documento inválido para o domínio, nada é gravado e o
   erro é mostrado; senha errada, arquivo adulterado ou pacote de versão inválida
   não alteram o cofre.
