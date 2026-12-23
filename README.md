# Patrimônio

Aplicativo desktop para organizar as finanças da família, acompanhar o patrimônio em reais e comparar cenários de longo prazo. As contas, os extratos e os investimentos ficam em um cofre local criptografado. O uso cotidiano funciona offline, sem cadastro.

**Versão 0.12.1 · Prévia para Linux amd64 · Pacote Debian (`.deb`)**

![Visão geral do Patrimônio com dados de uma família fictícia](docs/painel.png)

## O que você pode fazer

- **Conferir o mês:** importar OFX, CSV e XLSX, conciliar transferências, revisar categorias e comparar gastos com o orçamento.
- **Organizar a família:** definir perfis de acesso, dividir despesas, acompanhar aportes por integrante e separar espaços financeiros.
- **Acompanhar o patrimônio:** consolidar contas, cartões, investimentos, bens e dívidas em BRL. Sem cotação manual, os totais em outras moedas ficam parciais.
- **Planejar:** comparar financiamentos PRICE/SAC, simular aposentadoria, compra ou aluguel de imóvel e mudanças de renda.
- **Revisar os dados:** consultar auditoria, conferir a integridade financeira e agendar backups locais.

Open Finance, assistente de IA e sincronização entre dispositivos são opcionais. Provedores externos podem receber dados e cobrar pelo uso.

## Instalação no Linux

Se houver uma versão publicada em **Releases** no GitHub, baixe o `.deb` para `amd64` de uma fonte confiável. Confira a [assinatura do pacote](CONTRIBUTING.md#assinatura-e-atualizações) antes de instalar. Na pasta do download, ajuste a versão do exemplo:

```bash
sudo apt install ./Patrimonio_0.12.1_amd64.deb
patrimonio
```

O ambiente de referência é o Ubuntu 24.04 com interface gráfica. O pacote depende de GTK 3, WebKitGTK 4.1 e OpenSSL 3. Windows e macOS ainda não foram homologados.

## Primeiros passos

1. Crie um espaço financeiro com uma senha de pelo menos 10 caracteres. Gere uma chave de recuperação em **Configurações** e guarde-a fora do computador.
2. Cadastre uma conta fictícia com R$ 1.000 de saldo inicial. Registre uma despesa realizada de R$ 50. Confira se o saldo passou a R$ 950.
3. Experimente a [planilha de exemplo](tests/fixtures/extrato.xlsx) em **Importações**. Confira conta, datas, sinais e duplicatas na prévia antes de confirmar.
4. Em **Configurações → Dados e backup**, faça uma cópia e use **Conferir backup** para validar a recuperação.

> Comece com dados fictícios. Esta prévia ainda não passou por auditoria independente de segurança. Sem senha ou chave de recuperação válida, não há como abrir o cofre. As simulações são estimativas educacionais.

## Executar a partir do código

Com Node.js 22, Rust estável e as [dependências do Linux](CONTRIBUTING.md) instaladas, execute na raiz:

```bash
npm ci
npm run desktop
```

O Tauri inicia o Vite na porta 1420 e abre a janela do aplicativo. `npm run dev` sozinho serve apenas a interface. O [guia de contribuição](CONTRIBUTING.md) explica testes, Docker, empacotamento e publicação.

## Documentação

| Assunto | Guias |
|---|---|
| Uso diário | [Primeiro acesso, perfis e sincronização](docs/GUIA.md) · [Finanças e simuladores](docs/GUIA.md#finanças-e-simuladores) |
| Proteção de dados | [Backup e recuperação](docs/BACKUP.md) · [Segurança e comunicação de falhas](SECURITY.md) |
| Integrações | [Open Finance](docs/INTEGRACOES.md#open-finance) · [Gateway opcional](services/open-finance-gateway/README.md) · [Assistente de IA](docs/INTEGRACOES.md#assistente-de-ia) |
| Desenvolvimento | [Arquitetura](docs/ARQUITETURA.md) · [Contribuições](CONTRIBUTING.md) · [Assinatura e atualizações](CONTRIBUTING.md#assinatura-e-atualizações) |
| Distribuição | [CI/CD no GitHub Actions](CONTRIBUTING.md#cicd-no-github-actions) · [Publicar uma versão](CONTRIBUTING.md#publicar-uma-versão-no-github) |
| Evolução | [Histórico de versões](CHANGELOG.md) |

## Licença

Copyright (c) 2026 Bernardo Pissutti

O Patrimônio é distribuído sob a [GNU Affero General Public License, versão 3](LICENSE)
(`AGPL-3.0-only`), sem garantia de qualquer espécie, nos termos da licença.
