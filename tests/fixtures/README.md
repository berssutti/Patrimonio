# Fixtures fictícias reutilizáveis

Documentos JSON completos e **fictícios** (nomes, mundos "Fictício/Fictícia",
valores em centavos) para as telas futuras do plano de lacunas. Nenhum dado
real, credencial, hash de PIN, chave de API ou segredo está presente — os
perfis em `familia-ficticia.json` não têm `pinHash`.

São documentos da família aceitos pelo domínio atual (`domain::COLLECTIONS`):
ao carregá-los, as coleções ausentes são inicializadas vazias pelo snapshot.

| Arquivo | Uso previsto | Conteúdo |
|---|---|---|
| `familia-ficticia.json` | Família (Fase 7), diagnóstico, simuladores (Fase 5) e migração 5→6 | 2 integrantes, 2 perfis (owner/adult), contas BRL `joint`/`private`/`aggregate`, cartão, salário/moradia/mercado, transferência, 1 investimento, imóvel + financiamento, 2 objetivos, aportes por integrante, orçamento, 2 vínculos empregatícios fictícios (`employmentProfiles`, um `joint` e um `private`), 2 cenários salvos fictícios (`scenarios`, um `debt`/`joint` e um `retirement_mc`/`private`, sem efeito nos totais), integrantes com relacionamento/nascimento (`members`, Fase 7A) e 1 plano sucessório + 1 plano de educação fictícios (`successionPlans`/`educationPlans`, `joint`, sem efeito nos totais). Totais esperados (centavos, só BRL): patrimônio líquido 20.765.000, caixa 565.000, investimentos 200.000, receita 550.000, despesa 135.000. |
| `diagnostico-ficticio.json` | Diagnóstico/dashboard (Fase 1) | 3 meses (2024-01..03) de salário, moradia, mercado no cartão e aportes à reserva; conta reserva, investimento de liquidez, dívida, objetivos de reserva/imóvel e recorrência de moradia. Permite médias de 3 meses e fatura aberta. |
| `investimentos-ficticio.json` | Investimentos (Fase 4) | Posição BRL com valorização 100.000→110.000, ETF em USD (10 × 20, preço posterior 22, câmbio 5 → 5,10) e FII BRL, com emissor/custodiante, liquidez/vencimento e pontos CDI/IPCA (100→102 / 100→101) para os analíticos da Fase 4A; tributação estruturada (tributável 15% / isento / ETF sem regime ⇒ desconhecido), geografia declarada, avaliação com `source`/`updatedAt` e composição fictícia do ETF para o look-through da Fase 4B. Totais esperados: investimentos em BRL 262.200, patrimônio líquido 862.200 (caixa fictício 600.000 separado das posições). |
| `extrato.xlsx` | Importação XLSX (Fase 2) | Planilha binária mínima (OOXML montado à mão, sem dados reais): folha `Extrato` com cabeçalho Data/Descrição/Valor/Observação, datas de célula (serial Excel estilizado), uma data em texto `06/03/2025`, valores `-120.5`, `3000`, `-45.99` e descrições fictícias acentuadas; folha `Resumo` com Total `2833.51`. O parser Rust (`import_xlsx.rs`) confere as duas folhas e a equivalência com o CSV de mesmo conteúdo. |

## Como usar

- **Rust**: `include_str!("../../tests/fixtures/familia-ficticia.json")` a
  partir de `src-tauri/src/` (os testes em `vault.rs` já fazem isso) e
  `serde_json::from_str` para obter o documento; `domain::execute` com
  `{"type":"snapshot"}` valida o documento.
- **Vitest**: `import familiaFicticia from "./fixtures/familia-ficticia.json"`
  a partir de um teste em `tests/` (ver `tests/fixtures.test.ts`, que valida
  a estrutura das três fixtures e a ausência de campos secretos).

Os valores monetários são inteiros em centavos e as datas são em 2024
(no passado), para os snapshots serem determinísticos. Ao alterar uma
fixture, recalcule os totais acima e atualize as asserções que os usam.
