import { useCallback, useEffect, useRef, useState } from "react";
import type { AssistantScreenContext } from "../../contract";
import { useSnackbar } from "../../components/Snackbar";
import type { AiSettingsPayload, CallFn } from "./AiSettings";

export type { CallFn };

export interface ConversationSummary {
  id: string;
  title: string;
  updatedAt: string;
  messageCount: number;
}

export interface ToolRun {
  id: string;
  tool: string;
  args?: any;
  result?: any;
  createdAt?: string;
}

export interface ChatMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  createdAt: string;
  meta?: {
    provider?: string;
    model?: string;
    toolRuns?: ToolRun[];
    [key: string]: any;
  };
}

export interface AiApproval {
  id: string;
  provider: string;
  protocol: string;
  host: string;
  model: string;
  privacyMode: string;
  preview: string;
  payload?: any;
}

export type RunResult =
  | {
      status: "completed";
      conversationId: string;
      message: ChatMessage;
    }
  | {
      status: "approval_required";
      conversationId: string;
      approval: AiApproval;
    };

export type { AssistantScreenContext };

const CONTEXT_FILTER_KEYS = [
  "account",
  "category",
  "tag",
  "member",
  "kind",
  "status",
] as const;

/**
 * Limpa o contexto da tela antes do envio (Fase 6.5): só rótulos curtos
 * de uma linha, mês `YYYY-MM` válido e filtros nas chaves fechadas.
 * O backend repete a limpeza e aplica a pseudonimização — isto é apenas
 * defesa em profundidade e economia de banda. `null` = sem contexto.
 */
export function cleanScreenContext(
  context?: AssistantScreenContext | null,
): AssistantScreenContext | null {
  if (!context) return null;
  const label = (value: unknown, max = 80): string | undefined => {
    if (typeof value !== "string") return undefined;
    const cleaned = value.split(/\s+/).filter(Boolean).join(" ").slice(0, max);
    return cleaned || undefined;
  };
  const page = label(context.page, 60);
  const section = label(context.section, 60);
  const month =
    typeof context.month === "string" &&
    /^\d{4}-(0[1-9]|1[0-2])$/.test(context.month)
      ? context.month
      : undefined;
  const filters: Record<string, string> = {};
  for (const key of CONTEXT_FILTER_KEYS) {
    const value = label(context.filters?.[key]);
    if (value) filters[key] = value;
  }
  if (!page && !section && !month && !Object.keys(filters).length) return null;
  return {
    ...(page ? { page } : {}),
    ...(section ? { section } : {}),
    ...(month ? { month } : {}),
    ...(Object.keys(filters).length ? { filters } : {}),
  };
}

function errText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function isApprovalResult(result: any): result is {
  status: "approval_required";
  conversationId: string;
  approval: AiApproval;
} {
  return result?.status === "approval_required" && Boolean(result?.approval);
}

let tempCounter = 0;
function tempId(): string {
  tempCounter += 1;
  return `local-${Date.now()}-${tempCounter}`;
}

/**
 * Estado e operações do chat de IA compartilhados pela página
 * "Assistente IA" e pelo drawer contextual (Fase 6.5): os dois usam os
 * mesmos comandos (`ai_list_conversations`, `ai_create_conversation`,
 * `ai_get_conversation`, `ai_send_message`, `ai_approve`, `ai_cancel`,
 * `ai_delete_conversation`) e o mesmo escopo por perfil no backend,
 * então uma conversa criada numa superfície aparece na outra.
 * `getContext` (quando informado) fornece o contexto da tela atual a
 * cada envio; o drawer o passa, a página envia sem contexto.
 */
export function useAssistantChat({
  call,
  getContext,
}: {
  call: CallFn;
  getContext?: () => AssistantScreenContext | null | undefined;
}) {
  const [settingsData, setSettingsData] = useState<AiSettingsPayload | null>(
    null,
  );
  const [conversations, setConversations] = useState<ConversationSummary[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [activeTitle, setActiveTitle] = useState("");
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [draft, setDraft] = useState("");
  const [loading, setLoading] = useState(true);
  const [loadingConversation, setLoadingConversation] = useState(false);
  const [sending, setSending] = useState(false);
  const [creating, setCreating] = useState(false);
  const snackbar = useSnackbar();
  const [approval, setApproval] = useState<AiApproval | null>(null);
  const [approvalBusy, setApprovalBusy] = useState(false);
  const [error, setError] = useState("");
  const [conversationError, setConversationError] = useState<{
    id: string;
    message: string;
  } | null>(null);
  const createConversationRef = useRef<(() => Promise<string | null>) | null>(
    null,
  );
  const deleteConversationRef =
    useRef<((conversation: ConversationSummary) => Promise<void>) | null>(null);
  const approveApprovalRef = useRef<(() => Promise<void>) | null>(null);
  const cancelApprovalRef = useRef<(() => Promise<void>) | null>(null);
  const sendingRef = useRef(false);
  const approvalBusyRef = useRef(false);
  const openSequence = useRef(0);
  const getContextRef = useRef(getContext);
  getContextRef.current = getContext;

  const settings = settingsData?.settings;
  const privacyMode = settings?.privacyMode || "";
  const isDisabled = privacyMode === "disabled";
  const privacyLabel =
    settingsData?.privacyModes?.find((m) => m.id === privacyMode)?.label ||
    privacyMode ||
    "—";
  const activePreset = settingsData?.presets?.find(
    (p) => p.id === settings?.provider,
  );
  const requiresKey = Boolean(activePreset?.requiresKey);
  const missingKey =
    requiresKey && settingsData != null && !settingsData.hasKey;
  const monthlyBlocked = Boolean(settingsData?.monthlyUsage?.blocked);
  const composerBlocked =
    sending || approvalBusy || isDisabled || missingKey || monthlyBlocked;

  const refreshConversations = useCallback(async () => {
    const list = await call("ai_list_conversations");
    if (Array.isArray(list)) setConversations(list);
    return list;
  }, [call]);

  const loadAll = useCallback(async () => {
    setLoading(true);
    setError("");
    const [settingsResult, listResult] = await Promise.allSettled([
      call("ai_settings"),
      call("ai_list_conversations"),
    ]);
    if (settingsResult.status === "fulfilled") {
      if (settingsResult.value && typeof settingsResult.value === "object") {
        setSettingsData(settingsResult.value);
      }
    } else {
      setError(errText(settingsResult.reason));
    }
    if (listResult.status === "fulfilled") {
      if (Array.isArray(listResult.value)) {
        setConversations(listResult.value);
      }
    } else if (settingsResult.status === "fulfilled") {
      setError(errText(listResult.reason));
    }
    setLoading(false);
  }, [call]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const openConversation = useCallback(
    async (id: string) => {
      const sequence = ++openSequence.current;
      setLoadingConversation(true);
      setConversationError(null);
      try {
        const conv = await call("ai_get_conversation", { id });
        if (sequence !== openSequence.current) return;
        setActiveId(id);
        setActiveTitle(String(conv?.title || ""));
        setMessages(Array.isArray(conv?.messages) ? conv.messages : []);
        setConversationError(null);
      } catch (e) {
        if (sequence === openSequence.current) {
          setConversationError({ id, message: errText(e) });
        }
      } finally {
        if (sequence === openSequence.current) setLoadingConversation(false);
      }
    },
    [call],
  );

  const createConversation = useCallback(async (): Promise<string | null> => {
    setCreating(true);
    const token = snackbar.getSessionToken();
    try {
      const conv = await call("ai_create_conversation");
      const id = conv?.id ? String(conv.id) : null;
      if (!id) return null;
      const created: ConversationSummary = {
        id,
        title: String(conv.title || "Nova conversa"),
        updatedAt: String(conv.updatedAt || ""),
        messageCount: Number(conv.messageCount || 0),
      };
      openSequence.current += 1;
      setActiveId(id);
      setActiveTitle(created.title);
      setMessages([]);
      setConversationError(null);
      setConversations((current) => [
        created,
        ...current.filter((item) => item.id !== id),
      ]);
      return id;
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          errText(e).trim() || "Não foi possível criar a conversa.",
          {
            key: "ai.conversation.create",
            action: {
              label: "Tentar novamente",
              onClick: () => void createConversationRef.current?.(),
            },
          },
        );
      }
      return null;
    } finally {
      setCreating(false);
    }
  }, [call, snackbar]);

  createConversationRef.current = createConversation;

  const deleteConversation = useCallback(
    async (conversation: ConversationSummary) => {
      const token = snackbar.getSessionToken();
      try {
        await call("ai_delete_conversation", { id: conversation.id });
        setConversations((current) =>
          current.filter((item) => item.id !== conversation.id),
        );
        setConversationError((current) =>
          current?.id === conversation.id ? null : current,
        );
        setActiveId((current) => {
          if (current === conversation.id) {
            openSequence.current += 1;
            setActiveTitle("");
            setMessages([]);
            return null;
          }
          return current;
        });
        if (snackbar.isSessionCurrent(token)) {
          snackbar.success("Conversa excluída.", {
            key: "ai.conversation.delete",
          });
        }
      } catch (e) {
        if (snackbar.isSessionCurrent(token)) {
          snackbar.error(
            errText(e).trim() || "Não foi possível excluir a conversa.",
            {
              key: "ai.conversation.delete",
              action: {
                label: "Tentar novamente",
                onClick: () => void deleteConversationRef.current?.(conversation),
              },
            },
          );
        }
      }
    },
    [call, snackbar],
  );

  deleteConversationRef.current = deleteConversation;

  const reloadConversation = useCallback(
    async (conversationId: string, completedMessage?: ChatMessage) => {
      const sequence = openSequence.current;
      try {
        const conv = await call("ai_get_conversation", {
          id: conversationId,
        });
        if (sequence !== openSequence.current) return;
        const reloaded: ChatMessage[] | null = Array.isArray(conv?.messages)
          ? conv.messages
          : null;
        if (typeof conv?.title === "string" && conv.title) {
          setActiveTitle(conv.title);
        }
        if (reloaded && reloaded.length) {
          const hasReply =
            completedMessage != null &&
            reloaded.some(
              (m) =>
                m.id === completedMessage.id ||
                (m.role === "assistant" &&
                  m.content === completedMessage.content),
            );
          if (!completedMessage || hasReply) {
            setMessages(reloaded);
            return;
          }
        } else if (!completedMessage) {
          return;
        }
        if (completedMessage) {
          setMessages((current) =>
            current.some((m) => m.id === completedMessage.id)
              ? current
              : [...current, completedMessage],
          );
        }
      } catch {
        if (sequence !== openSequence.current) return;
        if (completedMessage) {
          setMessages((current) =>
            current.some((m) => m.id === completedMessage.id)
              ? current
              : [...current, completedMessage],
          );
        }
      }
    },
    [call],
  );

  const handleRunResult = useCallback(
    async (result: RunResult | any, fallbackConversationId: string | null) => {
      if (isApprovalResult(result)) {
        setApproval(result.approval);
        return;
      }
      if (result?.status === "completed") {
        setApproval(null);
        const conversationId =
          (result.conversationId as string) || fallbackConversationId || "";
        if (conversationId) setActiveId(conversationId);
        const assistantMessage = result.message as ChatMessage | undefined;
        if (conversationId) {
          await reloadConversation(conversationId, assistantMessage);
        } else if (assistantMessage) {
          setMessages((current) =>
            current.some((m) => m.id === assistantMessage.id)
              ? current
              : [...current, assistantMessage],
          );
        }
        try {
          await refreshConversations();
        } catch {
          // A resposta já está visível; a lista será recarregada na próxima abertura.
        }
      }
    },
    [refreshConversations, reloadConversation],
  );

  const sendMessage = useCallback(async () => {
    const text = draft.trim();
    if (!text || sendingRef.current || approval || missingKey || isDisabled) {
      return;
    }
    sendingRef.current = true;
    setSending(true);
    const token = snackbar.getSessionToken();
    const optimistic: ChatMessage = {
      id: tempId(),
      role: "user",
      content: text,
      createdAt: new Date().toISOString(),
    };
    setMessages((current) => [...current, optimistic]);
    setDraft("");
    let conversationId: string | null = activeId;
    let sendAttempted = false;
    try {
      if (!conversationId) {
        setCreating(true);
        try {
          const conv = await call("ai_create_conversation");
          conversationId = conv?.id ? String(conv.id) : null;
          if (conversationId) {
            const created: ConversationSummary = {
              id: conversationId,
              title: String(conv.title || "Nova conversa"),
              updatedAt: String(conv.updatedAt || ""),
              messageCount: Number(conv.messageCount || 0),
            };
            openSequence.current += 1;
            setActiveId(conversationId);
            setActiveTitle(created.title);
            setConversations((current) => [
              created,
              ...current.filter((item) => item.id !== conversationId),
            ]);
          }
        } finally {
          setCreating(false);
        }
      }
      if (!conversationId) {
        throw new Error(
          "Não foi possível criar uma conversa para enviar a mensagem.",
        );
      }
      sendAttempted = true;
      const context = cleanScreenContext(getContextRef.current?.());
      const result = await call("ai_send_message", {
        conversationId,
        text,
        ...(context ? { context } : {}),
      });
      await handleRunResult(result, conversationId);
    } catch (e) {
      let keptOptimistic = false;
      if (sendAttempted && conversationId) {
        // O backend salva a pergunta antes de chamar o provedor. Se a chamada
        // falhar depois disso, refletimos o estado real em vez de duplicar a
        // mensagem no próximo envio.
        try {
          const conv = await call("ai_get_conversation", {
            id: conversationId,
          });
          if (Array.isArray(conv?.messages) && conv.messages.length > 0) {
            setMessages(conv.messages);
            keptOptimistic = true;
          }
        } catch {
          // Mantém a mensagem otimista para o usuário tentar novamente.
          keptOptimistic = true;
        }
      }
      if (!keptOptimistic) {
        setMessages((current) => current.filter((m) => m.id !== optimistic.id));
        setDraft(text);
      }
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          errText(e).trim() || "Não foi possível enviar a mensagem.",
          { key: "ai.message.send" },
        );
      }
    } finally {
      sendingRef.current = false;
      setSending(false);
    }
  }, [
    activeId,
    approval,
    call,
    draft,
    handleRunResult,
    isDisabled,
    missingKey,
    snackbar,
  ]);

  const approveApproval = useCallback(async () => {
    if (!approval || approvalBusyRef.current) return;
    approvalBusyRef.current = true;
    setApprovalBusy(true);
    const token = snackbar.getSessionToken();
    const approvalId = approval.id;
    const conversationId = activeId;
    try {
      const result = await call("ai_approve", { approvalId });
      await handleRunResult(result, conversationId);
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          errText(e).trim() || "Não foi possível aprovar o envio.",
          {
            key: "ai.approval",
            action: {
              label: "Tentar novamente",
              onClick: () => void approveApprovalRef.current?.(),
            },
          },
        );
      }
    } finally {
      approvalBusyRef.current = false;
      setApprovalBusy(false);
    }
  }, [activeId, approval, call, handleRunResult, snackbar]);

  approveApprovalRef.current = approveApproval;

  const cancelApproval = useCallback(async () => {
    if (!approval || approvalBusyRef.current) return;
    approvalBusyRef.current = true;
    setApprovalBusy(true);
    const token = snackbar.getSessionToken();
    const approvalId = approval.id;
    const conversationId = activeId;
    try {
      await call("ai_cancel", { approvalId });
      setApproval(null);
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Envio cancelado. Nada foi enviado ao provedor.", {
          key: "ai.approval",
        });
      }
      if (conversationId) {
        try {
          const conv = await call("ai_get_conversation", {
            id: conversationId,
          });
          if (Array.isArray(conv?.messages)) setMessages(conv.messages);
        } catch {
          // Mantém as mensagens já exibidas.
        }
      }
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          errText(e).trim() || "Não foi possível cancelar o envio.",
          {
            key: "ai.approval",
            action: {
              label: "Tentar novamente",
              onClick: () => void cancelApprovalRef.current?.(),
            },
          },
        );
      }
    } finally {
      approvalBusyRef.current = false;
      setApprovalBusy(false);
    }
  }, [activeId, approval, call, snackbar]);

  cancelApprovalRef.current = cancelApproval;

  return {
    settingsData,
    settings,
    privacyMode,
    isDisabled,
    privacyLabel,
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
  };
}
