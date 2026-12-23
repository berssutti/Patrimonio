# Como contribuir

Para relatar um erro, informe versão, ambiente, passos, resultado esperado e resultado observado. Use [dados fictícios](tests/fixtures/README.md). Para problemas com informações sensíveis, siga a [política de segurança](SECURITY.md).

## Preparar o ambiente

O ambiente de referência do GitHub Actions usa Ubuntu 24.04 amd64, Node.js 22 com npm, Rust estável com Cargo e Python 3.12. O gateway é opcional. No Ubuntu, instale as bibliotecas nativas do Tauri 2:

```bash
sudo apt update
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev librsvg2-dev libssl-dev libxdo-dev python3-venv
```

Instale o [Node.js](https://nodejs.org/) e o [Rust via rustup](https://rustup.rs/). Na raiz do projeto:

```bash
node --version
cargo --version
npm ci
npm run desktop
```

A primeira compilação baixa dependências e pode consumir vários GiB. Use um perfil de sistema separado para testes com a interface: o aplicativo acessa dados locais pelo identificador `br.app.patrimonio`. Para isolar os arquivos de uma sessão de teste no Linux:

```bash
sandbox=$(mktemp -d)
XDG_DATA_HOME="$sandbox/data" XDG_CONFIG_HOME="$sandbox/config" npm run desktop
```

Isso não isola o cofre de credenciais do sistema operacional. Use apenas dados fictícios e o provedor de demonstração.

## Verificar as alterações

Execute a partir da raiz:

```bash
npm test
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml
python3 scripts/check-version.py
```

- **Vitest** testa componentes e fluxos com IPC simulado. Para um teste específico: `npm test -- tests/spaces.test.tsx`.
- **Build** verifica TypeScript e gera `dist/`. A imagem `docker build --target frontend -t patrimonio-frontend:check .` executa os testes e o build da interface. Ela não inclui o desktop.
- **Rust** testa domínio, permissões, persistência, migrações e integrações com servidores locais simulados. Para os dois testes de carga de 100 mil lançamentos, execute `cargo test --locked --manifest-path src-tauri/Cargo.toml -- --ignored load_test`.
- **Gateway** usa um ambiente Python próprio. Execute o bloco a seguir em outro terminal, a partir da raiz. Os testes dispensam credenciais da Pluggy.

```bash
cd services/open-finance-gateway
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements.txt
python -m pytest tests -q
```

## Preparar um pull request

1. Crie uma branch para a mudança e descreva o comportamento esperado. Inclua um teste de regressão quando corrigir um erro.
2. Consulte a [arquitetura](docs/ARQUITETURA.md), os contratos de [família](docs/ARQUITETURA.md#contrato-de-família) e [Open Finance](services/open-finance-gateway/README.md#contrato-http). Ao alterar persistência, siga o [checklist de coleções e tabelas](#persistência).
3. Nas telas, siga o [padrão de notificações](#notificações). Valide navegação por teclado, estados vazios e perfis restritos.
4. Atualize os guias afetados. Informe no PR os testes executados, as limitações e qualquer impacto sobre dados existentes. Confira `git diff --cached` antes de enviar.
5. Preserve `package-lock.json` e `src-tauri/Cargo.lock`. Não envie credenciais, arquivos de configuração pessoal, extratos reais, bancos, backups ou instalações locais de ferramentas.

## Persistência

Ao criar uma coleção ou tabela, confira os pontos abaixo. Indique no pull request quais se aplicam.

- [ ] **Domínio:** mantenha `domain::COLLECTIONS` e `family::ALL_COLLECTIONS` alinhadas. Valide tipos, datas, referências e valores inteiros em centavos. Abra também documentos anteriores sem a coleção.
- [ ] **Permissões:** defina o módulo e teste leitura, edição e exclusão com um perfil restrito. Confira visibilidade por titular, agregados e remoção de segredos no snapshot e nas consultas de IA.
- [ ] **Sincronização:** use `id` e `updatedAt`, registre exclusões em `syncTombstones` e teste conflitos e rejeição de documentos inválidos.
- [ ] **Banco:** para mudanças SQL, crie uma migração incremental em `src-tauri/migrations/`. Preserve migrações publicadas. Em `vault.rs`, revise criação, versão, migração e ativação da cópia. Teste instalação limpa, atualização e restauração de backup antigo com os mesmos saldos.
- [ ] **Auditoria:** grave alterações, partidas e auditoria na mesma transação. Verifique que consultas e simulações deixam o documento intacto.
- [ ] **Interface e testes:** atualize `src/contract.ts`, os testes Rust e Vitest, os exemplos fictícios e os guias afetados. Mantenha o uso essencial offline.

## Notificações

| Situação | Componente |
|---|---|
| Erro de campo ou problema persistente em uma seção | Mensagem junto ao campo ou `Alert` contextual |
| Resultado de uma ação | `useSnackbar` com chave estável, como `imports.batch.import` |
| Decisão do usuário | `Modal` ou `useConfirm` |
| Operação em andamento | Indicador de progresso no controle ou seção |

O Snackbar exibe sucesso por 4 s, informação por 5 s, aviso por 8 s e erro até o fechamento. Use `duration: null` quando a mensagem precisar permanecer. Uma nova mensagem com a mesma `key` substitui a anterior. Use `action` para desfazer ou repetir.

Em tarefas assíncronas, capture `getSessionToken()` antes do `await` e confira `isSessionCurrent` antes de notificar. Ao bloquear ou trocar de contexto, invalide a sessão. Não coloque saldos, nomes, credenciais ou dados pessoais na mensagem ou na chave. Teste foco, teclado, leitores de tela e pausa do temporizador. Veja [implementação e testes](src/components/Snackbar).

## Empacotar e testar no Linux

```bash
npm run tauri -- build --ci --bundles deb
version=$(node -p "require('./package.json').version")
dpkg-deb -f "src-tauri/target/release/bundle/deb/Patrimonio_${version}_amd64.deb" Package Version Architecture Depends
```

O resultado inclui `src-tauri/target/release/patrimonio` e o instalador em `src-tauri/target/release/bundle/deb/`. O build local não assina o pacote automaticamente.

Para testar instalação limpa, migração e reabertura em Docker, execute `bash tests/linux/homologar.sh`. O script usa o candidato da versão de `package.json`, o instalador histórico versionado em `tests/linux/fixtures/Patrimonio_0.6.0_amd64.deb` (com `SHA256SUMS` conferido) e uma imagem Ubuntu descartável. A construção da imagem requer rede; o teste dos pacotes roda sem rede. Os caminhos podem ser trocados pelas variáveis `PATRIMONIO_CANDIDATO_DEB` e `PATRIMONIO_ANTERIOR_DEB`.

## CI/CD no GitHub Actions

Em pushes de branches e pull requests, [Verificar Patrimônio](.github/workflows/check.yml)
executa em paralelo os testes do gateway (`gateway`) e a validação do desktop
(`linux`). O desktop confere as versões, executa Vitest e Cargo, testa a assinatura
com uma chave descartável e compila o aplicativo com Tauri (inclui TypeScript e Vite).
O instalador fica em **Actions → execução → Artifacts → `patrimonio-linux`**.
O workflow também é reutilizável (`workflow_call`) pelo pipeline de release, com a
tag a validar.

O processo de release tem dois workflows:

- [Versão e release](.github/workflows/release-please.yml) roda em pushes de `main` e usa
  o [Release Please](https://github.com/googleapis/release-please) para manter um PR de
  versão. Com [Conventional Commits](https://www.conventionalcommits.org/pt-br/), o PR
  atualiza a versão nos cinco manifestos (`package.json`, `package-lock.json`,
  `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` e `src-tauri/tauri.conf.json`) e em
  `.release-please-manifest.json`, o [histórico](CHANGELOG.md) e a tag `vX.Y.Z`. Ao fazer
  merge desse PR, o Release Please
  cria a tag e uma GitHub Release em **rascunho**. **Não altere versões nem crie tags
  manualmente** no fluxo normal.
- [Release assinada (Linux)](.github/workflows/release.yml) roda na tag `v*` (ou por
  `workflow_dispatch` apontando para a tag, após o Release Please criá-la). Ele exige que o
  commit da tag pertença ao histórico da `main`, usa esse SHA nos checkouts seguintes, chama
  a CI completa na tag, homologa o mesmo pacote em Docker, assina o `.deb`, gera
  `latest.json` e `SHA256SUMS`, anexa os artefatos ao rascunho, baixa os arquivos do
  rascunho e os compara byte a byte com os gerados localmente antes de publicar. O
  workflow exige o rascunho criado pelo Release Please: falhas de consulta à API
  interrompem a publicação, e a ausência do rascunho em execuções manuais deve ser
  recuperada criando o rascunho explicitamente (ver passo 6). Ao receber um push de tag
  feito manualmente, o workflow cria o rascunho. As publicações são serializadas, a
  lista de versões publicadas é percorrida com paginação e uma versão que não seja
  posterior às releases já publicadas é recusada. A publicação depende da aprovação do
  ambiente `production`.

O `.release-please-manifest.json` registra a versão inicial de referência (`0.12.1`) e o
`bootstrap-sha` limita o histórico a partir da ativação da automação; o primeiro PR de
versão será aberto quando houver um commit `fix:`, `feat:` ou de mudança incompatível
posterior ao merge. Commits de documentação, CI e manutenção não geram release sozinhos.

Antes da primeira publicação:

1. Em **Settings → Environments**, crie `production`. Em **Deployment branches and tags**,
   permita somente tags `v*`. Configure aprovação por um mantenedor se o plano permitir.
2. Cadastre a [chave de assinatura](#uso-em-cirelease) como secret `PATRIMONIO_UPDATER_PRIVATE_KEY_PEM` desse ambiente.
   Se ela já existir nos secrets gerais do repositório, remova a cópia geral após a migração.
3. Em **Settings → Rules → Rulesets**, proteja `main` exigindo `gateway` e `linux`.
   Restrinja criação, alteração e exclusão das tags `v*` aos mantenedores, permitindo que
   o **GitHub Actions** crie tags (o Release Please precisa dessa permissão).
4. O instalador histórico `Patrimonio_0.6.0_amd64.deb` é versionado em
   `tests/linux/fixtures/`, com `SHA256SUMS` correspondente
   (`e4c3434c1cd83dbd3667b624621e578ef9c4669d644d518249b40e84497ac3dc`). Nenhuma
   release ou tag auxiliar é necessária para a homologação.
5. Em **Settings → Actions → General**, habilite **Allow GitHub Actions to create and
   approve pull requests** para o Release Please abrir o PR de versão.

O PR de versão é criado pelo `GITHUB_TOKEN`; se o GitHub exibir o aviso de aprovação
de workflows nesse PR, aprove os checks para que `gateway` e `linux` sejam executados.

## Publicar uma versão no GitHub

1. Use Conventional Commits nos commits que entram na `main`: `fix:` gera versão de
   correção (patch), `feat:` gera versão menor (minor) e `feat!:`/`BREAKING CHANGE` gera
   versão menor enquanto o projeto estiver em `0.x` (`bump-minor-pre-major`). `docs:`,
   `chore:`, `ci:`, `test:`, `refactor:` e `build:` não geram release por si sós.
2. Revise o PR de versão aberto pelo Release Please: confira o `CHANGELOG.md`, a nova
   versão nos cinco manifestos e as observações de migração/compatibilidade. Faça o
   merge do PR.
3. O merge dispara o [Release Please](.github/workflows/release-please.yml), que cria a
   tag `vX.Y.Z` e a release em rascunho, e em seguida dispara a
   [release assinada](.github/workflows/release.yml) na tag. Acompanhe os jobs de CI,
   homologação, assinatura e anexos.
4. Aprove o job `publicar` em `production` se solicitado. A release só se torna pública
   no último passo; se a aprovação não vier, ela permanece em rascunho.
5. Confirme na release o `.deb`, o `.deb.minisig`, `latest.json` e `SHA256SUMS`. Confira
   a assinatura com a chave pública de confiança. Se oferecer o atualizador, valide URLs
   diretas sem redirecionamento.
6. Em caso de falha transitória antes da publicação, reexecute os jobs falhos na mesma
   execução da tag (o rascunho pode receber os anexos novamente). Para retomar um
   rascunho manualmente, execute:
   `gh workflow run release.yml --ref vX.Y.Z -f tag=vX.Y.Z`. Nesse fluxo o rascunho
   precisa existir (ele é criado pelo Release Please no fluxo normal); se ele não
   existir, crie-o explicitamente com
   `gh release create vX.Y.Z --draft --verify-tag --title "Patrimônio vX.Y.Z" --generate-notes`
   e reexecute o workflow. Falhas de consulta à API são interrompidas sem criar releases.
   O workflow falha se a release já estiver publicada e nunca sobrescreve uma versão
   pública; para corrigir algo já publicado, publique uma nova versão.

Para ensaiar o pipeline completo sem usar a chave de produção e sem publicar nada, dispare
a partir da branch atual (a tag informada precisa coincidir com a versão do commit; o modo
de ensaio não exige que o ref seja uma tag):

```bash
gh workflow run release.yml --ref main -f tag=v0.12.1 -f ensaio=true
```

O modo de ensaio executa CI e homologação, assina com uma chave descartável e deixa os
artefatos no artifact `release-ensaio`; o ambiente `production` não é acionado.

## Solução de problemas

| Sintoma | Verificação |
|---|---|
| Porta 1420 ocupada | Encerre outra instância do Vite. `npm run desktop` já inicia o servidor. |
| `webkit2gtk-4.1` ausente | Confira os pacotes `-dev` e execute `pkg-config --modversion webkit2gtk-4.1`. |
| Tela abre no navegador, mas o cofre não responde | Use a janela nativa iniciada pelo Tauri. |
| Chave de IA não persiste | Confira se o Secret Service da sessão gráfica está disponível e desbloqueado. |
| Atualizações não configuradas | O endpoint vem vazio por padrão; veja [Atualizações](#assinatura-e-atualizações). |

## Assinatura e atualizações

O Patrimônio pode verificar se existe uma versão mais nova e baixar o
pacote `.deb` **somente após conferir a assinatura minisign** dele. Tudo é
opcional: sem endpoint configurado ou sem rede, o aplicativo informa o
estado e continua funcionando normalmente offline.

### Conferir um pacote baixado manualmente

Baixe o `.deb` e o `.deb.minisig` correspondente na mesma pasta. Obtenha a
chave pública por um canal de confiança independente. Com Python 3 e uma
cópia confiável do projeto, use o arquivo público de duas linhas (`updater.pub`)
e ajuste os caminhos a partir da raiz:

```bash
python3 scripts/sign-release.py --verify ~/Downloads/Patrimonio_0.12.1_amd64.deb \
  --public-key-file ~/Downloads/updater.pub
```

Se a assinatura estiver ausente ou a verificação falhar, interrompa a instalação.
Para comparar a chave pública de uma versão conhecida, consulte `PUBLIC_KEY`
em [updater.rs](src-tauri/src/updater.rs).

### Fluxo

1. **Configurações → Atualizações** mostra a versão atual (leitura geral,
   qualquer perfil). Verificar e baixar exigem proprietário ou perfil com
   `manageUsers` (e não somente-leitura), autorizado de novo no backend
   (`updater::authorize_updater`).
2. O backend (`src-tauri/src/updater.rs`) busca o manifest JSON do
   endpoint com timeout, sem seguir redirecionamentos e com limite de
   1 MiB. Endpoint ausente ⇒ estado `not_configured`; erro de
   rede/timeout ⇒ estado `offline` (aviso na tela, nenhum erro propagado,
   nenhuma escrita no cofre).
3. O manifest é aceito apenas com versão bem-formada **maior** que a
   instalada, endereço HTTPS (HTTP só em loopback, para servidor local) e
   assinatura minisign presente. Sem isso, o estado é `invalid`.
4. O botão **Baixar e verificar** (visível só com atualização disponível)
   baixa o pacote com limite de 256 MiB e timeout, **verifica a
   assinatura minisign sobre os bytes antes de salvar qualquer arquivo**
   e só então pede o destino. Assinatura inválida, pacote adulterado ou
   chave divergente são rejeitados sem deixar arquivo.
5. A instalação do `.deb` verificado é **manual**
   (`sudo dpkg -i Patrimonio_<versão>_amd64.deb`): o aplicativo não pede
   senha de administrador nem instala nada sozinho. A assinatura prova a
   origem/integridade do pacote, não substitui a confiança no canal de
   distribuição.

O formato do manifest é o publicado por `scripts/sign-release.py`:

```json
{
  "version": "0.12.1",
  "notes": "Notas da versão",
  "pub_date": "2026-12-22T00:00:00Z",
  "platforms": {
    "linux-x86_64-deb": {
      "url": "https://exemplo.invalid/Patrimonio_0.12.1_amd64.deb",
      "signature": "<conteúdo completo do arquivo .deb.minisig>"
    }
  }
}
```

(`url`/`signature` na raiz também são aceitos como fallback.) O
verificador do aplicativo aceita os formatos minisign `Ed` (Ed25519 puro) e
`ED` (Ed25519 sobre BLAKE2b-512), exige o mesmo número de chave
na assinatura e na chave pública configurada e, havendo comentário
confiável, também a sua assinatura global. Arquivos assinados pelo
binário `minisign` oficial verificam no aplicativo e vice-versa.

### Configuração do endpoint

Por ordem de precedência:

1. Variável de ambiente `PATRIMONIO_UPDATER_ENDPOINT` (tempo de execução,
   sem recompilar);
2. `plugins.updater.endpoints` em `src-tauri/tauri.conf.json` (hoje
   vazio: `[]` — nenhum endpoint público é embutido por padrão).

Publicar um endpoint é responsabilidade do operador do release: um
arquivo estático `latest.json` (gerado pelo workflow de release) e o
`.deb` em URLs HTTPS diretas. O cliente recusa redirecionamentos. Links de download
do GitHub Releases podem retornar 302: para usar o atualizador, hospede ambos
em URLs estáveis que respondam com 200 e ajuste `platforms.linux-x86_64-deb.url`
no manifesto para o pacote assinado. A publicação no GitHub, por si só, não
configura o aplicativo.

| Limite | Valor |
|---|---|
| Manifest | 1 MiB, timeout de 15 s (conexão 10 s) |
| Pacote | 256 MiB, timeout de 300 s |
| Redirecionamentos | desabilitados (qualquer `3xx` é recusado) |
| Esquema | HTTPS; HTTP apenas `127.0.0.1`/`localhost`/`[::1]` |

### Chaves de assinatura

A chave privada de produção fica **fora do repositório**, nunca em
banco, backup, logs ou CI além do secret de release:

```bash
umask 077
# Só na primeira configuração. Nunca sobrescreva a chave de uma versão publicada.
mkdir -p ~/.config/patrimonio/updater-keys && chmod 700 ~/.config/patrimonio/updater-keys
openssl genpkey -algorithm ED25519 \
  -out ~/.config/patrimonio/updater-keys/updater-private.pem
chmod 600 ~/.config/patrimonio/updater-keys/updater-private.pem
```

Geralmente, porém, quem opera o release usa uma chave já gerada uma
única vez e guardada assim (com cópia de segurança criptografada fora
da máquina, pois perdê-la impede assinar releases — mas não invalida
versões já publicadas). A correspondente chave **pública** é derivada
com o próprio assinador e embutida em dois lugares, que um teste mantém
iguais:

```bash
python3 scripts/sign-release.py --print-public-key \
  --private-key-pem ~/.config/patrimonio/updater-keys/updater-private.pem
# → src-tauri/src/updater.rs (PUBLIC_KEY e PUBLIC_KEY_BASE64) e
#   src-tauri/tauri.conf.json (plugins.updater.pubkey)
```

O número de chave (keynum) do formato minisign é, neste processo,
derivado deterministicamente da chave pública
(`sha256("patrimonio-updater-v1" ‖ pubkey)[:8]`), o mesmo nos dois
lados. Se o operador preferir o binário `minisign` oficial
(`minisign -G`), os formatos de fio são os mesmos; o que vale é embutir
no aplicativo a chave pública correspondente à chave que assina.

### Uso em CI/release

Para cadastrar o PEM no ambiente `production`, use a interface do GitHub ou,
com o GitHub CLI autenticado na raiz do projeto:

```bash
gh secret set PATRIMONIO_UPDATER_PRIVATE_KEY_PEM --env production \
  < ~/.config/patrimonio/updater-keys/updater-private.pem
```

Somente o job `publicar` usa o ambiente e recebe permissão de escrita.
Ele baixa o `.deb` da própria execução, grava a chave em `$RUNNER_TEMP`
com permissão 0600 e remove o arquivo ao terminar a etapa de assinatura.
A publicação exige que a assinatura seja válida para a chave pública de
`tauri.conf.json`, salvo durante uma rotação planejada.

Assinar manualmente (fora de CI) é equivalente:

```bash
python3 scripts/sign-release.py --private-key-pem ~/.config/patrimonio/updater-keys/updater-private.pem Patrimonio_0.12.1_amd64.deb
python3 scripts/sign-release.py --verify Patrimonio_0.12.1_amd64.deb \
  --public-key-file updater.pub
```

### Rotação de chaves

1. Gere a nova chave fora do repositório e derive a nova pública.
2. Publique **uma** versão de transição ainda assinada com a chave
   antiga, já embutindo a **nova** chave pública no aplicativo
   (os usuários da chave antiga aceitam essa versão porque ela é
   assinada pela chave que eles confiam). Somente nessa publicação, defina
   a variável `PATRIMONIO_PREVIOUS_PUBLIC_KEY` em `production` com a linha
   Base64 da chave pública antiga para verificar a assinatura.
3. Remova a variável de transição e substitua o secret pelo novo PEM antes
   de publicar a versão seguinte.
4. Se a chave antiga for comprometida, revogue-a publicando uma versão
   com a nova chave embutida **e** distribuída por canal confiável
   (site/release), pedindo a instalação manual por cima da anterior —
   um pacote assinado pela chave comprometida não deve ser aceito
   depois que a revogação estiver publicada. Não há lista de revogação
   remota neste desenho.
