# Backup e recuperação

Um `.patrimonio` contém o banco criptografado de **um espaço inteiro**, incluindo todos os perfis, auditoria, conversas de IA, conexões bancárias e históricos. Quem obtiver uma cópia e a credencial correspondente poderá acessar esses dados.

## Criar e conferir uma cópia

1. Com um perfil administrador, abra **Configurações → Dados e backup → Fazer backup**. Salve fora da pasta de dados do aplicativo.
2. Escolha **Conferir backup**, informe a senha da cópia e selecione o arquivo. O aplicativo abre uma cópia temporária e verifica a integridade do banco sem substituir o espaço atual.
3. Compare nome do espaço, perfis, patrimônio e contagens. Guarde uma segunda cópia em outro dispositivo protegido. Repita antes de atualizar ou restaurar o aplicativo.

## Backup automático

Escolha uma pasta gravável fora do diretório de dados, ative o agendamento e salve. A periodicidade é de 1, 7 ou 30 dias. A retenção de 1 a 60 cópias por espaço se aplica aos arquivos automáticos. O agendamento cobre todos os espaços indexados.

O aplicativo confere os prazos ao desbloquear, ao recuperar o foco e a cada cinco minutos enquanto aberto. Com o aplicativo fechado, não há execução. Se aparecer um alerta de backup pendente, verifique a data da última cópia, o acesso à pasta e o espaço em disco.

Com uma pasta configurada, há também cópias preventivas antes de migração de esquema e restauração destrutiva. São mantidas até três cópias de pré-migração e cinco de pré-restauração por espaço.

## Escolher a forma de recuperação

| Situação | Procedimento |
|---|---|
| Movimentação excluída | Consulte a lixeira de movimentações em Configurações. A recuperação depende do histórico de auditoria e das permissões sobre os registros envolvidos. |
| Saldo inesperado | Confira a data, as cotações e os registros na central de integridade financeira. Consulte a auditoria antes de alterar dados. |
| Comparar uma cópia com os dados atuais | Em **Gerenciar espaços**, importe o backup como **novo espaço**. Abra com a credencial da cópia e confira os saldos. |
| Trocar de computador | No primeiro acesso, escolha **Restaurar backup**. Reconfigure as credenciais externas e confira os caminhos das pastas locais. |
| Voltar o espaço atual a uma data anterior | Faça e confira um backup do estado atual. Use **Restaurar backup** em Configurações. A operação substitui o conteúdo ativo e retorna à tela de bloqueio. |
| Esqueci a senha | Use a chave de recuperação no campo de senha, altere a senha, gere outra chave e faça novo backup. A troca invalida a chave anterior para o cofre atual. Backups antigos continuam exigindo as credenciais de quando foram criados. |

As credenciais de IA e Pluggy direta ficam no cofre do sistema operacional ou na sessão. O token do gateway e a senha de sincronização também ficam fora do backup. Um pacote `.patrimonio-sync` serve para mesclar registros entre dispositivos; mantenha backups independentes. Antes de sincronizar uma restauração, revise os demais dispositivos para evitar que alterações mais recentes voltem a ser aplicadas.
