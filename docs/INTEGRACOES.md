# Integrações opcionais

[Open Finance](#open-finance) · [Assistente de IA](#assistente-de-ia) · [Sincronização entre dispositivos](GUIA.md#espaços-e-sincronização)

Para conhecer o aplicativo sem transmitir dados a serviços externos, use o provedor de demonstração e mantenha a IA desativada.

## Open Finance

- Abra **Open Finance** na barra lateral (perfis precisam do módulo Open Finance;
  alterações exigem "Gerenciar integrações").
- Para conhecer o fluxo sem rede, adicione uma instituição em **Demo offline**,
  escolha as permissões e conecte.
- Para o gateway, informe a URL e o token opcional em **Gateway Open Finance**; o
  token fica apenas na memória da sessão e some ao bloquear/restaurar.
- Para a Pluggy direta, salve `Client ID` e `Client Secret` em **Pluggy (conexão
  direta)** (ficam no cofre do SO, nunca no banco/backup), use **Testar conexão
  com Pluggy** e escolha **Pluggy (direto)** em **Adicionar instituição**. O
  assistente oficial da Pluggy abre no aplicativo para autorizar a instituição.
  Requer credenciais próprias no painel da Pluggy e domínio/origem permitido
  quando exigido; a homologação com credenciais reais ainda está pendente.
- Sincronizações são idempotentes, aplicadas atomicamente ao cofre, e geram
  revisões pendentes quando uma transação já importada muda. Conexões têm
  consentimento, validade, política de sincronização (6, 12 ou 24 horas) e
  reconexão/revogação. Não há webhook nem sincronização com o aplicativo fechado.

### Gateway

Consulte o [guia do gateway](../services/open-finance-gateway/README.md) para instalar o serviço, definir as variáveis de ambiente, proteger o acesso e testar em sandbox. Use HTTPS e um token forte fora do ambiente de testes. A janela padrão de sincronização é de 365 dias. Produtos disponíveis variam por conector; confira os avisos de sincronização parcial antes de comparar saldos.

### Provedor Pluggy direto (sem gateway externo)

Para uso pessoal, o Patrimônio fala diretamente com a API v2 da Pluggy
(`https://api.pluggy.ai`) de dentro do próprio aplicativo:

- Na tela **Open Finance**, a seção **Pluggy (conexão direta)** recebe
  `Client ID` e `Client Secret` obtidos no painel da Pluggy. Eles são
  guardados no cofre do sistema operacional (Secret Service no Linux) por
  um serviço próprio; nunca entram no banco SQLCipher, no backup
  `.patrimonio`, no overview ou em logs. Sem cofre disponível, a sessão
  continua com as credenciais apenas em memória e a tela avisa.
- **Testar conexão com Pluggy** valida as credenciais (`POST /auth`).
- Em **Adicionar instituição**, o provedor **Pluggy (direto)** consulta o
  catálogo real (`/connectors?countries=BR`). Ao conectar, o aplicativo
  valida o conector, cria a conexão `pending_authorization` e abre o
  assistente oficial **Pluggy Connect** dentro do aplicativo (script da CDN
  oficial `cdn.pluggy.ai`, liberado no CSP do Tauri) usando um Connect Token
  de curta duração gerado sob demanda e não persistido.
- Ao concluir no assistente, o `itemId` é validado contra o conector (e
  contra o item esperado em reconexões), a conexão e o consentimento são
  ativados e a sincronização é executada; contas, transações, cartões e
  faturas, investimentos e operações de crédito seguem a mesma normalização
  do gateway. Reconectar gera novo Connect Token de atualização para o item
  existente; conexão revogada ou item inexistente gera nova autorização
  vinculada ao mesmo `id` local. Revogar remove o item na Pluggy (404 é
  tratado como sucesso) e preserva os dados locais.
- Autenticação da API: `POST /auth` troca `clientId`/`clientSecret` por uma
  API key (~2h) mantida apenas em memória, renovada com margem e uma vez em
  caso de 401/403. O cliente não segue redirecionamentos, tem timeouts,
  limite de tamanho de resposta e proteção contra loops de paginação.

Limites e validação pendente do modo direto:

- A homologação com credenciais reais da Pluggy segue pendente; a suíte usa
  servidor falso e valida o fluxo HTTP, paginação, renovação de API key,
  normalização, erros e ausência de segredos no cofre/backup.
- O assistente depende da CDN oficial da Pluggy e do domínio/origem do app
  permitido na configuração da aplicação Pluggy, quando exigido pelo painel.
  A janela principal do Tauri usa `onNewWindow: allowDefault` restrito a
  `https://pluggy.ai/**` e `https://*.pluggy.ai/**` para que o pop-up de
  autorização do MeuPluggy (`meu.pluggy.ai`) abra no WebView; sem essa
  permissão o Tauri recusa `window.open` e o MeuPluggy mostra “pop-up
  bloqueado” (configurações do Firefox não afetam o WebView do aplicativo).
  Bancos que usam OAuth podem exigir `oauthRedirectUri` (HTTPS ou deep link)
  cadastrado no painel; em desktop o widget tenta fechar a janela de
  autorização automaticamente, mas esse retorno precisa ser validado com o
  banco real.
- Continua sem webhooks: status do item consultado sob demanda e janela de
  transações fixa de 365 dias.

### Operações de crédito

**Crédito no Open Finance**: com a permissão **Financiamentos e
empréstimos** (nova, marcada por padrão ao conectar), a sincronização busca
as operações de crédito do provedor (gateway: `GET /loans` da Pluggy) e as
registra **uma única vez** por identificador externo — repetições nunca
duplicam. Quando a operação traz principal, taxa anual, prazo e data de
início, ela vira uma **conta do tipo Financiamento/empréstimo** (o saldo
devedor é calculado pelo cronograma, como no cadastro manual). Sem esses dados,
vira um **passivo manual** em Patrimônio com o saldo devedor informado pelo
provedor, atualizado a cada sincronização — nunca um cronograma com taxa
zero presumida. Mudança de termos (principal, taxa, prazo, sistema, início)
não sobrescreve o registro local: vira uma **revisão pendente** em Open
Finance para aprovar (aplica os novos termos) ou rejeitar (mantém o local e
não recria a revisão). O provedor `demo` offline inclui um financiamento
sintético no Banco Horizonte para testar o fluxo sem rede.

Limites: a disponibilidade do produto de crédito depende do conector (sem
suporte, o gateway devolve `loans: []` com aviso, sem derrubar o restante do
snapshot). Operações em moeda estrangeira mantêm a moeda original e seguem a
regra geral de câmbio manual (Patrimônio pode ficar parcial sem cotação);
contas/operações internacionais dependem do suporte do conector no
provedor. Conexões antigas sem a permissão `loans` não sincronizam crédito
até serem reconectadas marcando a nova permissão.

## Assistente de IA

1. Abra **Configurações > Inteligência artificial** com um perfil que gerencia a
   família. Escolha o provedor: o padrão é **OpenCode Go**
   (`https://opencode.ai/inference/go/openai/v1`, modelo `deepseek-v4.1-flash`);
   **OpenCode Console** atende pagamento por uso; Ollama/LM Studio/llama.cpp
   funcionam localmente; OpenRouter e DeepSeek são presets externos
   OpenAI-compatible. A OpenAI aceita Chat Completions (`openai`) ou a
   Responses API nativa (`openai_responses`, com ferramentas e leitura de
   uso). URLs e modelo podem ser editados.
2. Informe a chave de API. Ela é guardada no **cofre do sistema operacional**
   (Secret Service no Linux) por provedor/URL quando disponível — sobrevive
   a bloquear/desbloquear — e fica só na memória da sessão quando o cofre
   não está acessível (a tela avisa). Chaves nunca entram no banco, no
   backup, nos logs nem no documento da família; “Limpar chave” remove do
   cofre e da memória. *Testar conexão* envia somente uma frase curta, sem
   dados financeiros.
3. Escolha o modo de privacidade. **Local** só aceita Ollama ou loopback. Para
   provedores externos use **Pseudonimizado** (recomendado), **Agregado** ou
   **Personalizado**; em cada consulta externa uma janela mostra o provedor, o
   modelo e o JSON exato que será enviado para aprovação.
4. Em **Assistente IA**, as ferramentas consultam o snapshot redigido do perfil
   ativo: dados privados de outros integrantes nunca entram no contexto, e
   módulos desligados removem as ferramentas correspondentes. As respostas trazem
   **Fontes e cálculos** com as ferramentas chamadas.
5. Exemplos de ferramentas: `get_expense_split`, `preview_expense_split`,
   `get_goal_contributions`, `simulate_monte_carlo`, `simulate_retirement` e
   `simulate_real_estate`. As conversas são separadas por perfil (conversas
   antigas sem dono passam ao primeiro proprietário); aprovações pendentes não
   podem ser usadas por outro perfil. As configurações de IA ficam restritas a
   perfis que gerenciam a família.
6. O assistente não altera dados, não paga contas e não envia ordens de
   investimento. O OpenCode Go declara destinar-se a tráfego de agentes de
   programação: verifique os termos antes de usar dados reais ou distribuir o
   aplicativo.

Limites de IA mantidos: os modos de privacidade reduzem dados enviados, mas a
pergunta escrita e os resultados permitidos seguem para o provedor externo; não
há streaming token a token; o modo Agregado não recebe descrições de
estabelecimentos; a categorização aprende por regras, histórico confirmado e
estabelecimentos conhecidos lembrados pelo usuário, sem treinar modelos.

### Modelos e consumo

Em **Configurações → Inteligência artificial**, escolha modelos por atividade: categorização, conversa, investimentos, planejamento e dados sensíveis. Campos vazios herdam a configuração principal. Para dados sensíveis, você pode exigir um provedor local.

O modelo alternativo entra em ação em falhas transitórias de rede ou do serviço. Erros de autenticação, consentimento, privacidade e limite de consumo interrompem a consulta. Um envio externo pelo provedor alternativo exige nova aprovação.

Confira chamadas, tokens e custo mensal estimado em dólares. O aplicativo diferencia chamadas com estimativa de tokens e preço desconhecido. Revise o limite mensal antes de aumentar o orçamento.

### Assistente contextual e relatórios

O botão flutuante abre a conversa do perfil ativo na tela atual. Revise o contexto e os filtros antes de enviar. Em **Assistente IA** ou **Relatórios**, abra uma revisão para marcar como lida e consulte as evidências de cada conclusão. **Explicar com IA** prepara uma pergunta para sua revisão.

Para gerar uma revisão mensal, escolha um mês na central ou ative o agendamento nas configurações de IA, indicando um dia entre 1 e 28. A verificação ocorre ao desbloquear e a cada minuto com o aplicativo aberto. Se houver meses em atraso, apenas a revisão vencida mais recente é gerada automaticamente.
