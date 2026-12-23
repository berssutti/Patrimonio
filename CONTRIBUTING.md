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

Para testar instalação limpa, migração e reabertura em Docker, coloque também `Patrimonio_0.6.0_amd64.deb` de uma fonte confiável na mesma pasta. Execute `bash tests/linux/homologar.sh`. O script usa o candidato da versão de `package.json` e uma imagem Ubuntu descartável. A construção da imagem requer rede; o teste dos pacotes roda sem rede.

## CI/CD no GitHub Actions

Em pushes de branches e pull requests, [Verificar Patrimônio](.github/workflows/check.yml)
executa em paralelo os testes do gateway (`gateway`) e a validação do desktop
(`linux`). O desktop confere as versões, executa Vitest e Cargo, testa a assinatura
com uma chave descartável e compila o aplicativo com Tauri (inclui TypeScript e Vite).
O instalador fica em **Actions → execução → Artifacts → `patrimonio-linux`**.
Para ensaiar o fluxo sem publicar, use **Actions → Release assinada (Linux) → Run workflow**.

Antes da primeira publicação:

1. Em **Settings → Environments**, crie `production`. Em **Deployment branches and tags**,
   permita somente tags `v*`. Configure aprovação por um mantenedor se o plano permitir.
2. Cadastre a [chave de assinatura](#uso-em-cirelease) como secret desse ambiente.
   Se ela já existir nos secrets gerais do repositório, remova a cópia geral após a migração.
3. Em **Settings → Rules → Rulesets**, proteja `main` exigindo `gateway` e `linux`.
   Restrinja criação, alteração e exclusão das tags `v*` aos mantenedores.

## Publicar uma versão no GitHub

1. Confira a licença de distribuição, habilite relatos privados de vulnerabilidades, proteja a branch principal e restrinja a criação de tags `v*` a mantenedores. Revise as permissões e os segredos do Actions.
2. Alinhe a versão em `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` e `src-tauri/tauri.conf.json`. Atualize o [histórico](CHANGELOG.md) e os exemplos do README.
3. Confira a [configuração do ambiente](#cicd-no-github-actions) e a correspondência da chave pública embutida com a chave privada mantida fora do projeto.
4. Escolha um commit aprovado de `main`. A [release](.github/workflows/release.yml) executa a CI completa para a tag e só publica se os dois jobs passarem.
5. No commit aprovado, crie e envie a tag correspondente, por exemplo `git tag -a v0.12.1 -m "Patrimônio 0.12.1"` e `git push origin v0.12.1`. O workflow por tag falha sem a chave de assinatura.
6. Aprove o deploy em `production` se solicitado. Confirme na release o `.deb`, a assinatura `.deb.minisig` e `latest.json`. Confira a assinatura com a chave pública de confiança. Se oferecer o atualizador, valide URLs diretas sem redirecionamento. O workflow falha se a release já existir; preserve versões publicadas e use uma nova versão para correções.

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
