import "./assistant.css";
import React, { useEffect, useId, useRef, useState } from "react";
import {
  Bot,
  LoaderCircle,
  Plus,
  Send,
  ShieldCheck,
  X,
} from "lucide-react";
import { formatMonth } from "../../ui";
import { Alert } from "../../components/Alert";
import type {
  AssistantScreenContext,
  CallFn,
} from "./useAssistantChat";
import { useAssistantChat } from "./useAssistantChat";

export type { AssistantScreenContext };

const FILTER_LABELS: Record<string, string> = {
  account: "conta",
  category: "categoria",
  tag: "tag",
  member: "integrante",
  kind: "tipo",
  status: "situação",
};

/** Resumo legível do contexto enviado (o mesmo que vai ao provedor). */
function contextSummary(context?: AssistantScreenContext | null): string {
  if (!context) return "";
  const parts: string[] = [];
  if (context.page) parts.push(context.page);
  if (context.section) parts.push(context.section);
  if (context.month) parts.push(formatMonth(context.month));
  for (const [key, value] of Object.entries(context.filters ?? {})) {
    if (value) parts.push(`${FILTER_LABELS[key] || key}: ${value}`);
  }
  return parts.join(" · ");
}

export function AssistantDrawer({
  call,
  context,
  canUseAi,
  hiddenOnCurrentPage = false,
  open: controlledOpen,
  onOpenChange,
  initialDraft,
  initialDraftNonce,
}: {
  call: CallFn;
  /** Contexto da tela atual (página/mês/filtros), atualizado pelo shell. */
  context?: AssistantScreenContext | null;
  /** Falso quando o perfil não tem o módulo `ai`: nada é renderizado. */
  canUseAi: boolean;
  /** Verdadeiro na própria página do Assistente IA (superfície completa). */
  hiddenOnCurrentPage?: boolean;
  /** Abertura controlada pelo shell (ex.: "Explicar com IA" de um relatório). */
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** Pergunta pré-preenchida ao abrir (não enviada automaticamente). */
  initialDraft?: string;
  /** Muda a cada pedido de explicação para reaplicar o mesmo texto. */
  initialDraftNonce?: number;
}) {
  const [internalOpen, setInternalOpen] = useState(false);
  const open = controlledOpen ?? internalOpen;
  const setOpen = (next: boolean) => {
    if (controlledOpen === undefined) setInternalOpen(next);
    onOpenChange?.(next);
  };
  const buttonRef = useRef<HTMLButtonElement | null>(null);
  const drawerId = useId().replace(/[:]/g, "");
  const panelId = `ai-drawer-${drawerId}`;

  if (!canUseAi || hiddenOnCurrentPage) return null;

  const close = () => {
    setOpen(false);
    buttonRef.current?.focus({ preventScroll: true });
  };

  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        className="ai-fab"
        aria-label="Abrir assistente IA"
        aria-expanded={open}
        aria-haspopup="dialog"
        aria-controls={panelId}
        onClick={() => setOpen(true)}
      >
        <Bot size={18} aria-hidden="true" />
        <span>Assistente IA</span>
      </button>
      {open && (
        <AssistantDrawerPanel
          id={panelId}
          call={call}
          context={context ?? null}
          onClose={close}
          initialDraft={initialDraft}
          initialDraftNonce={initialDraftNonce}
        />
      )}
    </>
  );
}

function AssistantDrawerPanel({
  id,
  call,
  context,
  onClose,
  initialDraft,
  initialDraftNonce,
}: {
  id: string;
  call: CallFn;
  context: AssistantScreenContext | null;
  onClose: () => void;
  initialDraft?: string;
  initialDraftNonce?: number;
}) {
  const uid = useId().replace(/[:]/g, "");
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const approvalRef = useRef<HTMLElement | null>(null);
  const contextRef = useRef(context);
  contextRef.current = context;

  const chat = useAssistantChat({
    call,
    getContext: () => contextRef.current,
  });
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
    sendMessage,
    approveApproval,
    cancelApproval,
  } = chat;

  const summary = contextSummary(context);
  const shownPreview = approval
    ? approval.preview == null
      ? ""
      : typeof approval.preview === "string"
        ? approval.preview
        : JSON.stringify(approval.preview, null, 2)
    : "";

  // Pergunta pré-preenchida (ex.: "Explicar com IA" de um relatório):
  // só preenche o campo — o envio continua exigindo ação do usuário e
  // todas as aprovações/privacidade do chat.
  useEffect(() => {
    if (initialDraft) setDraft(initialDraft);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialDraftNonce]);

  // Foco inicial no campo de mensagem; Esc fecha o drawer (ou cancela a
  // aprovação em curso, como a modal da página completa faria).
  useEffect(() => {
    const timer = window.setTimeout(() => textareaRef.current?.focus(), 0);
    return () => window.clearTimeout(timer);
  }, []);

  useEffect(() => {
    if (approval) approvalRef.current?.focus({ preventScroll: true });
  }, [approval]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (approval && !approvalBusy) {
        void cancelApproval();
      } else if (!approvalBusy) {
        onClose();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [approval, approvalBusy, cancelApproval, onClose]);

  function handleComposerKeyDown(
    e: React.KeyboardEvent<HTMLTextAreaElement>,
  ) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if (!composerBlocked && draft.trim()) void sendMessage();
    }
  }

  return (
    <>
      <div
        className="ai-drawer-backdrop"
        aria-hidden="true"
        onClick={onClose}
      />
      <section
        id={id}
        className="ai-drawer"
        role="dialog"
        aria-modal="false"
        aria-label="Assistente IA contextual"
      >
        <div className="ai-drawer-head">
          <div>
            <h2>Assistente IA</h2>
            <p className="subtitle">
              Mesmo histórico da página Assistente IA, com o contexto
              desta tela.
            </p>
          </div>
          <button
            type="button"
            className="icon-button"
            aria-label="Fechar assistente"
            title="Fechar assistente"
            onClick={onClose}
          >
            <X size={18} aria-hidden="true" />
          </button>
        </div>

        {summary && (
          <p className="ai-drawer-context" role="note">
            <ShieldCheck size={14} aria-hidden="true" />
            <span>
              <strong>Contexto atual:</strong> {summary}. Apenas rótulos
              da tela são enviados, com a privacidade do provedor.
            </span>
          </p>
        )}

        {loading ? (
          <p role="status">Carregando assistente…</p>
        ) : isDisabled ? (
          <p className="muted" role="status">
            Inteligência artificial desativada neste espaço. Reative em
            Configurações &gt; Inteligência artificial.
          </p>
        ) : (
          <>
            <p className="ai-drawer-privacy">
              Privacidade: {privacyLabel}
              {settings?.provider ? ` · ${settings.provider}` : ""}
              {settings?.model ? ` · ${settings.model}` : ""}
            </p>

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
                message="Falta a chave do provedor nesta sessão. Configure a chave em Configurações > Inteligência artificial."
              />
            )}
            {monthlyBlocked && (
              <Alert
                variant="warning"
                message="Limite mensal de IA atingido. Aumente o limite em Configurações > Inteligência artificial para continuar."
              />
            )}

            <div className="ai-drawer-conversations">
              <label className="field" htmlFor={`${uid}-conversation`}>
                <span>Conversa</span>
                <select
                  id={`${uid}-conversation`}
                  aria-label="Conversa"
                  value={activeId ?? ""}
                  onChange={(e) => {
                    if (e.target.value) void openConversation(e.target.value);
                  }}
                >
                  <option value="">
                    {activeTitle || "Selecione uma conversa salva"}
                  </option>
                  {conversations.map((conversation) => (
                    <option key={conversation.id} value={conversation.id}>
                      {conversation.title || "Nova conversa"}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                className="button secondary small"
                disabled={creating}
                onClick={() => void createConversation()}
              >
                {creating ? (
                  <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
                ) : (
                  <Plus size={16} aria-hidden="true" />
                )}
                Nova conversa
              </button>
            </div>

            {conversationError && (
              <Alert
                variant="error"
                message={conversationError.message}
                action={{
                  label: "Tentar novamente",
                  onClick: () => void openConversation(conversationError.id),
                }}
                onDismiss={() => setConversationError(null)}
                dismissLabel="Fechar mensagem de erro"
              />
            )}

            {loadingConversation ? (
              <p role="status">Carregando conversa…</p>
            ) : messages.length ? (
              <div
                className="ai-messages ai-drawer-messages"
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
                      </div>
                      <div className="ai-message-content">
                        {message.content}
                      </div>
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
              <p className="muted ai-drawer-empty">
                Nenhuma mensagem ainda. Pergunte sobre esta tela ou crie
                uma nova conversa.
              </p>
            )}

            {approval && (
              <section
                ref={approvalRef}
                tabIndex={-1}
                className="ai-drawer-approval"
                aria-label="Aprovação de envio ao provedor"
              >
                <h3>Aprovar envio ao provedor?</h3>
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
                    <dt>Privacidade</dt>
                    <dd>{approval.privacyMode || "—"}</dd>
                  </div>
                </dl>
                <h4 className="ai-approval-subhead">
                  Prévia do que será enviado
                </h4>
                <pre className="ai-approval-preview">
                  {shownPreview || "—"}
                </pre>
                <div className="ai-drawer-approval-actions">
                  <button
                    type="button"
                    className="button secondary"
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
              </section>
            )}

            <form
              className="ai-composer ai-drawer-composer"
              onSubmit={(e) => {
                e.preventDefault();
                void sendMessage();
              }}
            >
              <label className="field" htmlFor={`${uid}-message`}>
                <span>Mensagem para o assistente</span>
                <textarea
                  id={`${uid}-message`}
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
                  Enter envia · Shift+Enter quebra a linha · Esc fecha
                </span>
                <button
                  type="submit"
                  className="button"
                  disabled={composerBlocked || !draft.trim()}
                >
                  {sending ? (
                    <LoaderCircle className="icon-spin" size={16} aria-hidden="true" />
                  ) : (
                    <Send size={16} aria-hidden="true" />
                  )}
                  Enviar
                </button>
              </div>
            </form>
          </>
        )}
      </section>
    </>
  );
}

export default AssistantDrawer;
