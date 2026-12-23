import "./assistant.css";
import React, { useEffect, useRef } from "react";
import {
  Bot,
  LoaderCircle,
  Plus,
  Send,
  ShieldCheck,
  Sparkles,
  Trash2,
} from "lucide-react";
import { EmptyState, Modal, formatDate } from "../../ui";
import { Alert } from "../../components/Alert";
import type { CallFn } from "./AiSettings";
import { useAssistantChat } from "./useAssistantChat";

export type {
  AiApproval,
  AssistantScreenContext,
  CallFn,
  ChatMessage,
  ConversationSummary,
  RunResult,
  ToolRun,
} from "./useAssistantChat";

const SUGGESTIONS = [
  "Quanto gastei por categoria no último mês?",
  "Como está minha carteira?",
  "Quando alcanço essa meta?",
  "Quais despesas recorrentes eu tenho?",
];

function timeLabel(iso?: string): string {
  if (!iso) return "";
  const date = formatDate(iso);
  const timeMatch = /T(\d{2}:\d{2})/.exec(iso);
  return timeMatch ? `${date} ${timeMatch[1]}` : date;
}

export type AssistantExplainRequest = {
  question: string;
  context?: import("../../contract").AssistantScreenContext | null;
  nonce: number;
};

export function AssistantPage({
  call,
  reportsSection,
  explainRequest,
}: {
  call: CallFn;
  /**
   * Central de relatórios proativos (6D) montada pelo shell acima do
   * chat; ausente em usos standalone/testes antigos, onde nada muda.
   */
  reportsSection?: React.ReactNode;
  /** "Explicar com IA" de um relatório: pré-preenche pergunta+contexto. */
  explainRequest?: AssistantExplainRequest | null;
}) {
  const explainContextRef = useRef(explainRequest?.context ?? null);
  explainContextRef.current = explainRequest?.context ?? null;
  const {
    settings,
    privacyLabel,
    isDisabled,
    missingKey,
    monthlyBlocked,
    composerBlocked,
    conversations,
    activeId,
    activeTitle,
    messages,
    draft,
    setDraft,
    loading,
    loadingConversation,
    sending,
    creating,
    approval,
    approvalBusy,
    error,
    setError,
    conversationError,
    setConversationError,
    loadAll,
    openConversation,
    createConversation,
    deleteConversation,
    sendMessage,
    approveApproval,
    cancelApproval,
  } = useAssistantChat({
    call,
    getContext: () => explainContextRef.current,
  });
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const approvalBusyRef = useRef(false);
  approvalBusyRef.current = approvalBusy;

  function handleComposerKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if (!composerBlocked && draft.trim()) void sendMessage();
    }
  }

  function pickSuggestion(text: string) {
    setDraft(text);
    textareaRef.current?.focus();
  }

  // "Explicar com IA" de um relatório proativo: pré-preenche a pergunta
  // (o contexto vai junto no próximo envio). Nada é enviado sozinho.
  const explainNonce = explainRequest?.nonce;
  useEffect(() => {
    if (explainRequest?.question) {
      setDraft(explainRequest.question);
      const timer = window.setTimeout(() => textareaRef.current?.focus(), 0);
      return () => window.clearTimeout(timer);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [explainNonce]);

  const previewText = approval
    ? approval.preview == null
      ? ""
      : typeof approval.preview === "string"
        ? approval.preview
        : JSON.stringify(approval.preview, null, 2)
    : "";
  const payloadText =
    approval?.payload == null
      ? ""
      : typeof approval.payload === "string"
        ? approval.payload
        : JSON.stringify(approval.payload, null, 2);
  const shownPreview = previewText || payloadText;

  return (
    <section className="ai-assistant" aria-label="Assistente financeiro">
      <div className="heading">
        <div className="heading-copy">
          <h1>Assistente financeiro</h1>
          <p className="subtitle">
            Pergunte sobre gastos, carteira, metas e recorrências a partir dos
            dados do cofre desbloqueado neste computador. Envios a provedores
            externos só acontecem após você revisar e aprovar a prévia.
          </p>
        </div>
      </div>

      {reportsSection}

      {loading ? (
        <p role="status">Carregando assistente…</p>
      ) : isDisabled ? (
        <div className="card">
          <EmptyState
            icon={<ShieldCheck size={22} aria-hidden="true" />}
            title="Inteligência artificial desativada"
          >
            A IA está desativada neste espaço. Você pode reativá-la em
            Configurações &gt; Inteligência artificial — o restante do app
            continua funcionando normalmente.
          </EmptyState>
        </div>
      ) : (
        <>
          <div className="ai-privacy-banner" role="note">
            <ShieldCheck size={16} aria-hidden="true" />
            <span>
              <strong>Privacidade: {privacyLabel}.</strong>{" "}
              {settings?.provider ? `Provedor ${settings.provider}` : ""}
              {settings?.model ? ` · modelo ${settings.model}` : ""}. Envios
              externos exigem sua aprovação prévia, e o assistente não altera
              dados financeiros.
            </span>
          </div>

          {error && (
            <Alert
              variant="error"
              message={error}
              action={{ label: "Tentar novamente", onClick: () => void loadAll() }}
              onDismiss={() => setError("")}
              dismissLabel="Fechar mensagem de erro"
            />
          )}
          {missingKey && (
            <Alert
              variant="warning"
              message="Falta a chave do provedor nesta sessão. Configure a chave em Configurações > Inteligência artificial para conversar com o assistente."
            />
          )}
          {monthlyBlocked && (
            <Alert
              variant="warning"
              message="Limite mensal de IA atingido. Aumente o limite em Configurações > Inteligência artificial para continuar."
            />
          )}

          <div className="ai-layout">
            <aside className="card" aria-label="Conversas">
              <div className="panel-head">
                <div>
                  <h2>Conversas</h2>
                  <p className="subtitle">Suas conversas salvas neste espaço</p>
                </div>
              </div>
              <button
                type="button"
                className="button"
                disabled={creating}
                onClick={() => void createConversation()}
              >
                {creating ? (
                  <LoaderCircle
                    className="icon-spin"
                    size={16}
                    aria-hidden="true"
                  />
                ) : (
                  <Plus size={16} aria-hidden="true" />
                )}
                Nova conversa
              </button>
              {conversations.length ? (
                <ul
                  className="ai-conversations-list section-space"
                  aria-label="Conversas salvas"
                >
                  {conversations.map((conversation) => {
                    const title = conversation.title || "Nova conversa";
                    const isActive = conversation.id === activeId;
                    return (
                      <li
                        key={conversation.id}
                        className={
                          "ai-conversation-item" +
                          (isActive ? " ai-conversation-item--active" : "")
                        }
                      >
                        <button
                          type="button"
                          className="ai-conversation-main"
                          aria-label={`Abrir conversa ${title}`}
                          aria-current={isActive ? "true" : undefined}
                          onClick={() => void openConversation(conversation.id)}
                        >
                          <span className="ai-conv-title">{title}</span>
                          <span className="muted">
                            {timeLabel(conversation.updatedAt)}
                            {conversation.messageCount != null
                              ? ` · ${conversation.messageCount} ${
                                  conversation.messageCount === 1
                                    ? "mensagem"
                                    : "mensagens"
                                }`
                              : ""}
                          </span>
                        </button>
                        <button
                          type="button"
                          className="icon-button danger ai-conversation-delete"
                          aria-label={`Excluir conversa ${title}`}
                          title="Excluir conversa"
                          onClick={() => void deleteConversation(conversation)}
                        >
                          <Trash2 size={15} aria-hidden="true" />
                        </button>
                      </li>
                    );
                  })}
                </ul>
              ) : (
                <p className="muted section-space">
                  Nenhuma conversa ainda. Crie uma nova conversa para começar.
                </p>
              )}
            </aside>

            <section
              className="card ai-chat"
              aria-label="Conversa com o assistente"
            >
              <div className="ai-chat-head">
                <div>
                  <h2>{activeTitle || "Conversa"}</h2>
                  <p className="subtitle">
                    Modo {privacyLabel.toLowerCase()} · somente dados do cofre
                    desbloqueado
                  </p>
                </div>
                <span className="metric-icon" aria-hidden="true">
                  <Bot size={16} />
                </span>
              </div>

              {conversationError && (
                <Alert
                  variant="error"
                  message={conversationError.message}
                  action={{
                    label: "Tentar novamente",
                    onClick: () =>
                      void openConversation(conversationError.id),
                  }}
                  onDismiss={() => setConversationError(null)}
                  dismissLabel="Fechar mensagem de erro"
                />
              )}

              {loadingConversation ? (
                <p role="status">Carregando conversa…</p>
              ) : messages.length ? (
                <div
                  className="ai-messages"
                  aria-label="Mensagens da conversa"
                  aria-live="polite"
                >
                  {messages.map((message) => {
                    const toolRuns = Array.isArray(message.meta?.toolRuns)
                      ? message.meta.toolRuns
                      : [];
                    return (
                      <article
                        key={message.id}
                        className={
                          "ai-message ai-message--" +
                          (message.role === "user" ? "user" : "assistant")
                        }
                      >
                        <div className="ai-message-head">
                          <strong>
                            {message.role === "user" ? "Você" : "Assistente"}
                          </strong>
                          {message.createdAt && (
                            <time dateTime={message.createdAt}>
                              {timeLabel(message.createdAt)}
                            </time>
                          )}
                        </div>
                        <div className="ai-message-content">
                          {message.content}
                        </div>
                        {message.meta?.provider || message.meta?.model ? (
                          <p className="ai-message-meta">
                            {[message.meta.provider, message.meta.model]
                              .filter(Boolean)
                              .join(" · ")}
                          </p>
                        ) : null}
                        {toolRuns.length > 0 && (
                          <details className="ai-sources">
                            <summary>Fontes e cálculos</summary>
                            <div className="details-body ai-tool-runs">
                              {toolRuns.map((run, index) => (
                                <div
                                  className="ai-tool-run"
                                  key={run.id || `${run.tool}-${index}`}
                                >
                                  <strong>{run.tool}</strong>
                                  {run.args !== undefined && (
                                    <>
                                      <span className="muted">Argumentos</span>
                                      <pre>
                                        {JSON.stringify(run.args, null, 2)}
                                      </pre>
                                    </>
                                  )}
                                  <span className="muted">Resultado</span>
                                  <pre>
                                    {JSON.stringify(run.result, null, 2)}
                                  </pre>
                                </div>
                              ))}
                            </div>
                          </details>
                        )}
                      </article>
                    );
                  })}
                </div>
              ) : (
                <>
                  <div className="ai-messages">
                    <EmptyState
                      icon={<Sparkles size={22} aria-hidden="true" />}
                      title={
                        activeId
                          ? "Faça sua primeira pergunta"
                          : "Nenhuma conversa selecionada"
                      }
                    >
                      {activeId
                        ? "Pergunte sobre gastos, carteira, metas ou recorrências. Nada é enviado a um provedor externo sem a sua aprovação."
                        : "Selecione uma conversa salva ou crie uma nova conversa para começar."}
                    </EmptyState>
                  </div>
                  <div
                    className="ai-suggestions"
                    aria-label="Sugestões de perguntas"
                  >
                    {SUGGESTIONS.map((suggestion) => (
                      <button
                        key={suggestion}
                        type="button"
                        className="button secondary small"
                        onClick={() => pickSuggestion(suggestion)}
                      >
                        {suggestion}
                      </button>
                    ))}
                  </div>
                </>
              )}

              {messages.length > 0 && (
                <div
                  className="ai-suggestions"
                  aria-label="Sugestões de perguntas"
                >
                  {SUGGESTIONS.map((suggestion) => (
                    <button
                      key={suggestion}
                      type="button"
                      className="button secondary small"
                      onClick={() => pickSuggestion(suggestion)}
                    >
                      {suggestion}
                    </button>
                  ))}
                </div>
              )}

              <form
                className="ai-composer"
                onSubmit={(e) => {
                  e.preventDefault();
                  void sendMessage();
                }}
              >
                <label className="field" htmlFor="ai-message-input">
                  <span>Mensagem para o assistente</span>
                  <textarea
                    id="ai-message-input"
                    ref={textareaRef}
                    aria-label="Mensagem para o assistente"
                    value={draft}
                    disabled={composerBlocked}
                    onChange={(e) => setDraft(e.target.value)}
                    onKeyDown={handleComposerKeyDown}
                    placeholder="Pergunte sobre suas finanças…"
                    rows={3}
                  />
                </label>
                <div className="ai-composer-actions">
                  <span className="field-hint">
                    Enter envia · Shift+Enter quebra a linha
                  </span>
                  <button
                    type="submit"
                    className="button"
                    disabled={composerBlocked || !draft.trim()}
                  >
                    {sending ? (
                      <LoaderCircle
                        className="icon-spin"
                        size={16}
                        aria-hidden="true"
                      />
                    ) : (
                      <Send size={16} aria-hidden="true" />
                    )}
                    Enviar
                  </button>
                </div>
              </form>
            </section>
          </div>
        </>
      )}

      {approval && (
        <Modal
          title="Aprovar envio ao provedor?"
          size="lg"
          className="ai-approval-modal"
          onClose={() => {
            if (!approvalBusyRef.current) void cancelApproval();
          }}
        >
          <p className="subtitle ai-approval-intro">
            Nada foi enviado ainda. Revise o destino e exatamente o que será
            enviado antes de aprovar.
          </p>
          <dl className="meta-grid ai-approval-meta">
            <div>
              <dt>Provedor</dt>
              <dd>{approval.provider || "—"}</dd>
            </div>
            <div>
              <dt>Destino (host)</dt>
              <dd>{approval.host || "—"}</dd>
            </div>
            <div>
              <dt>Modelo</dt>
              <dd>{approval.model || "—"}</dd>
            </div>
            <div>
              <dt>Protocolo</dt>
              <dd>{approval.protocol || "—"}</dd>
            </div>
            <div>
              <dt>Modo de privacidade</dt>
              <dd>{approval.privacyMode || "—"}</dd>
            </div>
            <div>
              <dt>Identificador da aprovação</dt>
              <dd>{approval.id}</dd>
            </div>
          </dl>

          <h3 className="ai-approval-subhead">Prévia do que será enviado</h3>
          <pre className="ai-approval-preview">{shownPreview || "—"}</pre>
          {payloadText && payloadText !== shownPreview && (
            <>
              <h3 className="ai-approval-subhead">Dados (JSON)</h3>
              <pre className="ai-approval-preview">{payloadText}</pre>
            </>
          )}
          <p className="field-hint ai-approval-note">
            Ao aprovar, somente esta prévia é enviada ao destino acima. Ao
            cancelar, nada é enviado.
          </p>

          <div className="modal-actions">
            <button
              type="button"
              className="button secondary"
              data-autofocus
              disabled={approvalBusy}
              onClick={() => void cancelApproval()}
            >
              Cancelar envio
            </button>
            <button
              type="button"
              className="button"
              disabled={approvalBusy}
              onClick={() => void approveApproval()}
            >
              {approvalBusy && (
                <LoaderCircle
                  className="icon-spin"
                  size={16}
                  aria-hidden="true"
                />
              )}
              Aprovar envio
            </button>
          </div>
        </Modal>
      )}
    </section>
  );
}

export default AssistantPage;
