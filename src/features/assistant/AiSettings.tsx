import "./assistant.css";
import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import {
  KeyRound,
  LoaderCircle,
  ShieldCheck,
} from "lucide-react";
import { Badge, ProgressBar, formatMonth } from "../../ui";
import { Alert } from "../../components/Alert";
import { useSnackbar } from "../../components/Snackbar";
import { NumericInput } from "../../numeric";
import type {
  AiActivityModelOverride,
  AiFallbackSettings,
  AiKeyStoreInfo,
  AiMonthlyUsage,
  AiPriceOverride,
  AiReportSchedule,
} from "../../contract";

export type {
  AiActivityModelOverride,
  AiFallbackSettings,
  AiKeyStoreInfo,
  AiMonthlyUsage,
  AiPriceOverride,
  AiReportSchedule,
};

export type CallFn = (
  cmd: string,
  args?: Record<string, unknown>,
) => Promise<any>;

export type AiProtocol =
  | "openai"
  | "openai_responses"
  | "anthropic"
  | "ollama";

export interface AiSettingsValues {
  provider: string;
  protocol: AiProtocol | string;
  baseUrl: string;
  model: string;
  privacyMode: string;
  temperature: number;
  maxTokens: number;
  monthlyLimitUsd: number;
  allowedTools: string[] | null;
  /** Fase 6.1/6C: provedor/modelo por atividade (ausente = tudo herdado). */
  activityModels?: Record<string, AiActivityModelOverride> | null;
  fallback?: AiFallbackSettings | null;
  /** Preços configurados (Fase 6.2): preservados ao salvar, sem edição aqui. */
  pricingOverrides?: AiPriceOverride[] | null;
  /** Agendamento dos relatórios proativos (Fase 6.6, editável na 6C). */
  reportSchedule?: AiReportSchedule | null;
}

export interface AiPreset {
  id: string;
  name: string;
  protocol: string;
  baseUrl: string;
  model: string;
  requiresKey: boolean;
  local: boolean;
  note: string;
}

export interface AiPrivacyMode {
  id: string;
  label: string;
  description: string;
}

export interface AiToolInfo {
  name: string;
  description: string;
}

export interface AiSettingsPayload {
  settings: AiSettingsValues;
  hasKey: boolean;
  presets: AiPreset[];
  privacyModes: AiPrivacyMode[];
  tools: AiToolInfo[];
  /** Fase 6A (backend): consumo do mês, cofre do SO e chaves por endpoint. */
  monthlyUsage?: AiMonthlyUsage;
  keyStore?: AiKeyStoreInfo;
  keys?: Record<string, boolean>;
  activities?: Array<{ id: string; label: string; description: string }>;
  pricingDefaults?: Array<Record<string, unknown>>;
  /** Agendamento efetivo (6B): presente mesmo sem settings.reportSchedule. */
  reportSchedule?: AiReportSchedule;
}

const FALLBACK_PRESETS: AiPreset[] = [
  {
    id: "opencode",
    name: "OpenCode Go",
    protocol: "openai",
    baseUrl: "https://opencode.ai/inference/go/openai/v1",
    model: "deepseek-v4.1-flash",
    requiresKey: true,
    local: false,
    note: "Endpoint OpenAI-compatible do OpenCode Go. Requer assinatura e chave do Console.",
  },
  {
    id: "opencode_payg",
    name: "OpenCode Console",
    protocol: "openai",
    baseUrl: "https://opencode.ai/inference/openai/v1",
    model: "deepseek-v4.1-flash",
    requiresKey: true,
    local: false,
    note: "OpenCode Console (pagamento por uso). Requer chave de API.",
  },
  {
    id: "openai",
    name: "OpenAI",
    protocol: "openai",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4.1-mini",
    requiresKey: true,
    local: false,
    note: "API da OpenAI. Confirme o modelo disponível na sua conta.",
  },
  {
    id: "anthropic",
    name: "Anthropic",
    protocol: "anthropic",
    baseUrl: "https://api.anthropic.com/v1",
    model: "claude-sonnet-4-5",
    requiresKey: true,
    local: false,
    note: "API Messages da Anthropic.",
  },
  {
    id: "ollama",
    name: "Ollama (local)",
    protocol: "ollama",
    baseUrl: "http://127.0.0.1:11434",
    model: "qwen3:8b",
    requiresKey: false,
    local: true,
    note: "Modelo local via Ollama. Não requer chave.",
  },
  {
    id: "lmstudio",
    name: "LM Studio (local)",
    protocol: "openai",
    baseUrl: "http://127.0.0.1:1234/v1",
    model: "local-model",
    requiresKey: false,
    local: true,
    note: "Servidor local do LM Studio. Informe o modelo carregado.",
  },
  {
    id: "llamacpp",
    name: "llama.cpp (local)",
    protocol: "openai",
    baseUrl: "http://127.0.0.1:8080/v1",
    model: "llama-cpp",
    requiresKey: false,
    local: true,
    note: "llama-server local (OpenAI-compatible).",
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    protocol: "openai",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "openai/gpt-4.1-mini",
    requiresKey: true,
    local: false,
    note: "OpenRouter (OpenAI-compatible). Configure o preço do modelo para estimar o custo.",
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    protocol: "openai",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
    requiresKey: true,
    local: false,
    note: "API da DeepSeek (OpenAI-compatible).",
  },
  {
    id: "custom",
    name: "Personalizado",
    protocol: "openai",
    baseUrl: "",
    model: "",
    requiresKey: true,
    local: false,
    note: "URL base, modelo e protocolo informados manualmente.",
  },
];

const FALLBACK_PRIVACY_MODES: AiPrivacyMode[] = [
  {
    id: "local",
    label: "Local",
    description:
      "Somente provedores locais (loopback). Nenhum dado sai deste computador.",
  },
  {
    id: "aggregate",
    label: "Agregado",
    description:
      "Envia apenas totais e valores agregados, sem descrições individuais.",
  },
  {
    id: "pseudonymized",
    label: "Pseudonimizado",
    description:
      "Identificadores pessoais são substituídos antes do envio ao provedor.",
  },
  {
    id: "custom",
    label: "Personalizado",
    description:
      "Escolha exatamente quais ferramentas de consulta ficam disponíveis.",
  },
  {
    id: "disabled",
    label: "Desativado",
    description:
      "O assistente fica indisponível. O restante do app continua funcionando.",
  },
];

const FALLBACK_ACTIVITIES: Array<{
  id: string;
  label: string;
  description: string;
}> = [
  {
    id: "categorization",
    label: "Categorização",
    description: "Classificação de lançamentos importados/sugeridos.",
  },
  {
    id: "chat_simple",
    label: "Conversa simples",
    description: "Assistente IA e perguntas rápidas.",
  },
  {
    id: "investment_analysis",
    label: "Análise de investimentos",
    description: "Perguntas e análises de carteira/investimentos.",
  },
  {
    id: "complex_planning",
    label: "Planejamento complexo",
    description: "Simulações e planejamento de várias etapas.",
  },
  {
    id: "sensitive_data",
    label: "Dados sensíveis",
    description:
      "Atividade marcada que deve ficar em provedor local quando “exigir provedor local” está ativo.",
  },
];

const PROTOCOL_OPTIONS: Array<{ value: string; label: string }> = [
  { value: "openai", label: "OpenAI" },
  { value: "openai_responses", label: "OpenAI Responses" },
  { value: "anthropic", label: "Anthropic" },
  { value: "ollama", label: "Ollama" },
];

type ActivityDraft = {
  custom: boolean;
  provider: string;
  protocol: string;
  baseUrl: string;
  model: string;
  temperature: string;
  maxTokens: string;
  privacyMode: string;
  localOnly: boolean;
  apiKey: string;
  raw: AiActivityModelOverride | null;
};

type FallbackDraft = {
  enabled: boolean;
  provider: string;
  protocol: string;
  baseUrl: string;
  model: string;
  temperature: string;
  maxTokens: string;
  apiKey: string;
};

type FormState = {
  provider: string;
  protocol: string;
  baseUrl: string;
  model: string;
  privacyMode: string;
  temperature: string;
  maxTokens: string;
  monthlyLimitUsd: string;
  allowedTools: string[] | null;
  activityIds: string[];
  activities: Record<string, ActivityDraft>;
  fallbackDraft: FallbackDraft;
  /** Preços configurados (6.2): preservados ao salvar, sem edição aqui. */
  pricingOverrides: AiPriceOverride[] | null;
  reportEnabled: boolean;
  reportDayOfMonth: string;
};

function errText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** Mensagem operacional segura para a Snackbar: nunca ecoa chave digitada. */
function safeMessage(
  raw: string,
  fallback: string,
  secrets: Array<string | undefined>,
): string {
  const text = raw.trim();
  if (!text) return fallback;
  let out = text;
  for (const secret of secrets) {
    if (secret && secret.length >= 4) {
      out = out.split(secret).join("[chave oculta]");
    }
  }
  return out.trim() || fallback;
}

function draftFromOverride(
  override: AiActivityModelOverride | null | undefined,
): ActivityDraft {
  return {
    custom: override != null,
    provider: String(override?.provider ?? ""),
    protocol: String(override?.protocol ?? ""),
    baseUrl: String(override?.baseUrl ?? ""),
    model: String(override?.model ?? ""),
    temperature:
      override?.temperature == null ? "" : String(override.temperature),
    maxTokens: override?.maxTokens == null ? "" : String(override.maxTokens),
    privacyMode: String(override?.privacyMode ?? ""),
    localOnly: override?.localOnly === true,
    apiKey: "",
    raw: override ?? null,
  };
}

function fallbackDraftFrom(
  fallback: AiFallbackSettings | null | undefined,
): FallbackDraft {
  return {
    enabled: fallback != null,
    provider: String(fallback?.provider ?? "custom"),
    protocol: String(fallback?.protocol ?? "openai"),
    baseUrl: String(fallback?.baseUrl ?? ""),
    model: String(fallback?.model ?? ""),
    temperature:
      fallback?.temperature == null ? "" : String(fallback.temperature),
    maxTokens:
      fallback?.maxTokens == null ? "" : String(fallback.maxTokens),
    apiKey: "",
  };
}

function formFromSettings(
  settings: AiSettingsValues,
  payload?: AiSettingsPayload | null,
): FormState {
  const activityIds = Array.from(
    new Set([
      ...(payload?.activities?.map((a) => a.id) ?? []),
      ...FALLBACK_ACTIVITIES.map((a) => a.id),
      ...Object.keys(settings?.activityModels ?? {}),
    ]),
  );
  const activities: Record<string, ActivityDraft> = {};
  for (const id of activityIds) {
    activities[id] = draftFromOverride(settings?.activityModels?.[id]);
  }
  // O payload traz o agendamento efetivo mesmo quando as configurações
  // antigas não gravavam settings.reportSchedule.
  const schedule =
    settings?.reportSchedule ?? payload?.reportSchedule ?? null;
  return {
    provider: String(settings?.provider ?? "opencode"),
    protocol: String(settings?.protocol ?? "openai"),
    baseUrl: String(settings?.baseUrl ?? ""),
    model: String(settings?.model ?? ""),
    privacyMode: String(settings?.privacyMode ?? "aggregate"),
    temperature:
      settings?.temperature == null ? "" : String(settings.temperature),
    maxTokens: settings?.maxTokens == null ? "" : String(settings.maxTokens),
    monthlyLimitUsd:
      settings?.monthlyLimitUsd == null ? "" : String(settings.monthlyLimitUsd),
    allowedTools: Array.isArray(settings?.allowedTools)
      ? [...settings.allowedTools]
      : null,
    activityIds,
    activities,
    fallbackDraft: fallbackDraftFrom(settings?.fallback),
    pricingOverrides: settings?.pricingOverrides ?? null,
    reportEnabled: schedule?.enabled === true,
    reportDayOfMonth: String(schedule?.dayOfMonth ?? 1),
  };
}

/** Monta `activityModels` dos drafts; campo vazio herda o principal. */
function activityModelsFromForm(
  form: FormState,
): Record<string, AiActivityModelOverride> | null {
  const out: Record<string, AiActivityModelOverride> = {};
  for (const id of form.activityIds) {
    const draft = form.activities[id];
    if (!draft?.custom) continue;
    const merged: AiActivityModelOverride = { ...(draft.raw ?? {}) };
    const setText = (
      key: "provider" | "protocol" | "baseUrl" | "model" | "privacyMode",
      value: string,
    ) => {
      const trimmed = value.trim();
      if (trimmed) merged[key] = trimmed;
      else delete merged[key];
    };
    setText("provider", draft.provider);
    setText("protocol", draft.protocol);
    setText("baseUrl", draft.baseUrl);
    setText("model", draft.model);
    setText("privacyMode", draft.privacyMode);
    if (draft.temperature.trim() === "") delete merged.temperature;
    else merged.temperature = Number(draft.temperature);
    if (draft.maxTokens.trim() === "") delete merged.maxTokens;
    else merged.maxTokens = Math.trunc(Number(draft.maxTokens));
    if (draft.localOnly) merged.localOnly = true;
    else delete merged.localOnly;
    out[id] = merged;
  }
  return Object.keys(out).length ? out : null;
}

function fallbackFromForm(form: FormState): AiFallbackSettings | null {
  const draft = form.fallbackDraft;
  if (!draft.enabled) return null;
  return {
    provider: draft.provider.trim(),
    protocol: draft.protocol.trim(),
    baseUrl: draft.baseUrl.trim(),
    model: draft.model.trim(),
    temperature:
      draft.temperature.trim() === "" ? null : Number(draft.temperature),
    maxTokens:
      draft.maxTokens.trim() === ""
        ? null
        : Math.trunc(Number(draft.maxTokens)),
  };
}

function formatUsd(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(Number(value))) return "—";
  return new Intl.NumberFormat("pt-BR", {
    style: "currency",
    currency: "USD",
    minimumFractionDigits: 2,
    maximumFractionDigits: 6,
  }).format(Number(value));
}

function formatCount(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(Number(value))) return "—";
  return Number(value).toLocaleString("pt-BR");
}

/** `key_id` do backend (`provedor|URL sem barra final`) para ler `keys`. */
function endpointKeyId(provider: string, baseUrl: string): string {
  return `${provider}|${baseUrl.trim().replace(/\/+$/, "")}`;
}

export function AiSettings({ call }: { call: CallFn }) {
  const snackbar = useSnackbar();
  const uid = useId().replace(/[:]/g, "");
  const ids = {
    provider: `${uid}-provider`,
    protocol: `${uid}-protocol`,
    baseUrl: `${uid}-base-url`,
    model: `${uid}-model`,
    apiKey: `${uid}-api-key`,
    temperature: `${uid}-temperature`,
    maxTokens: `${uid}-max-tokens`,
    monthlyLimit: `${uid}-monthly-limit`,
  };

  const [data, setData] = useState<AiSettingsPayload | null>(null);
  const [form, setForm] = useState<FormState>(() =>
    formFromSettings({
      provider: "opencode",
      protocol: "openai",
      baseUrl: "",
      model: "",
      privacyMode: "aggregate",
      temperature: 0,
      maxTokens: 0,
      monthlyLimitUsd: 0,
      allowedTools: null,
    }),
  );
  const [apiKey, setApiKey] = useState("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [testing, setTesting] = useState(false);
  const [error, setError] = useState("");
  const busyRef = useRef(false);
  const testConnectionRef = useRef<(() => Promise<void>) | null>(null);
  const busy = saving || testing || clearing;

  const presets = data?.presets?.length ? data.presets : FALLBACK_PRESETS;
  const privacyModes = data?.privacyModes?.length
    ? data.privacyModes
    : FALLBACK_PRIVACY_MODES;
  const tools = data?.tools ?? [];
  const hasKey = Boolean(data?.hasKey);
  const usage = data?.monthlyUsage;
  const keyStore = data?.keyStore;
  const keyStorePersistent = Boolean(
    keyStore?.available && keyStore?.persistent,
  );
  const activityList = (() => {
    const catalog = data?.activities?.length
      ? data.activities
      : FALLBACK_ACTIVITIES;
    {
      const merged = [...catalog];
      for (const id of form.activityIds) {
        if (!merged.some((a) => a.id === id)) {
          merged.push({
            id,
            label: FALLBACK_ACTIVITIES.find((a) => a.id === id)?.label ?? id,
            description:
              FALLBACK_ACTIVITIES.find((a) => a.id === id)?.description ?? "",
          });
        }
      }
      return merged;
    }
  })();
  const selectedPreset = presets.find((p) => p.id === form.provider);
  const protocolOptions = PROTOCOL_OPTIONS.some(
    (o) => o.value === form.protocol,
  )
    ? PROTOCOL_OPTIONS
    : [
        ...PROTOCOL_OPTIONS,
        { value: form.protocol, label: form.protocol || "Protocolo" },
      ];

  const applyPayload = useCallback((payload: AiSettingsPayload) => {
    setData(payload);
    if (payload?.settings) {
      setForm(formFromSettings(payload.settings, payload));
    }
  }, []);

  function updateActivity(
    id: string,
    patch: Partial<ActivityDraft>,
  ) {
    setForm((current) => ({
      ...current,
      activities: {
        ...current.activities,
        [id]: { ...current.activities[id], ...patch },
      },
    }));
  }

  function handleActivityProvider(id: string, provider: string) {
    const preset = presets.find((p) => p.id === provider);
    updateActivity(id, {
      provider,
      ...(preset
        ? {
            protocol: preset.protocol,
            baseUrl: preset.baseUrl,
            model: preset.model,
          }
        : {}),
    });
  }

  function handleFallbackProvider(provider: string) {
    const preset = presets.find((p) => p.id === provider);
    setForm((current) => ({
      ...current,
      fallbackDraft: {
        ...current.fallbackDraft,
        provider,
        ...(preset
          ? {
              protocol: preset.protocol,
              baseUrl: preset.baseUrl,
              model: preset.model,
            }
          : {}),
      },
    }));
  }

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const payload = await call("ai_settings");
      if (payload && typeof payload === "object") applyPayload(payload);
    } catch (e) {
      setError(errText(e));
    } finally {
      setLoading(false);
    }
  }, [call, applyPayload]);

  useEffect(() => {
    void load();
  }, [load]);

  function handleProvider(provider: string) {
    const preset = presets.find((p) => p.id === provider);
    setForm((current) => {
      let privacyMode = current.privacyMode;
      if (preset?.local && ["aggregate", "pseudonymized"].includes(privacyMode)) {
        privacyMode = "local";
      } else if (preset && !preset.local && privacyMode === "local") {
        privacyMode = "pseudonymized";
      }
      return {
        ...current,
        privacyMode,
        provider,
        ...(preset
          ? {
              protocol: preset.protocol,
              baseUrl: preset.baseUrl,
              model: preset.model,
            }
          : {}),
      };
    });
  }

  function handlePrivacyMode(mode: string) {
    setForm((current) => ({
      ...current,
      privacyMode: mode,
      allowedTools:
        mode === "custom"
          ? (current.allowedTools ?? tools.map((t) => t.name))
          : current.allowedTools,
    }));
  }

  function toggleTool(name: string, checked: boolean) {
    setForm((current) => {
      const selected = current.allowedTools ?? [];
      return {
        ...current,
        allowedTools: checked
          ? Array.from(new Set([...selected, name]))
          : selected.filter((tool) => tool !== name),
      };
    });
  }

  function settingsFromForm(): AiSettingsValues {
    return {
      provider: form.provider,
      protocol: form.protocol,
      baseUrl: form.baseUrl.trim(),
      model: form.model.trim(),
      privacyMode: form.privacyMode,
      temperature: Number(form.temperature) || 0,
      maxTokens: Math.trunc(Number(form.maxTokens)) || 0,
      monthlyLimitUsd: Number(form.monthlyLimitUsd) || 0,
      allowedTools:
        form.privacyMode === "custom"
          ? (form.allowedTools ?? tools.map((t) => t.name))
          : null,
      activityModels: activityModelsFromForm(form),
      fallback: fallbackFromForm(form),
      pricingOverrides: form.pricingOverrides,
      reportSchedule: {
        enabled: form.reportEnabled,
        frequency: "monthly",
        dayOfMonth:
          Math.trunc(Number(form.reportDayOfMonth)) ||
          1,
      },
    };
  }

  /** Chaves digitadas para endpoints próprios (atividades/fallback). */
  function endpointKeysFromForm(): Record<string, string> | null {
    const keys: Record<string, string> = {};
    for (const id of form.activityIds) {
      const draft = form.activities[id];
      if (draft?.custom && draft.apiKey) keys[id] = draft.apiKey;
    }
    if (form.fallbackDraft.enabled && form.fallbackDraft.apiKey) {
      keys.fallback = form.fallbackDraft.apiKey;
    }
    return Object.keys(keys).length ? keys : null;
  }

  function clearDraftKeys() {
    setForm((current) => {
      const activities: Record<string, ActivityDraft> = {};
      for (const [id, draft] of Object.entries(current.activities)) {
        activities[id] = { ...draft, apiKey: "" };
      }
      return {
        ...current,
        activities,
        fallbackDraft: { ...current.fallbackDraft, apiKey: "" },
      };
    });
  }

  function draftSecrets(): Array<string | undefined> {
    return [
      apiKey,
      ...Object.values(form.activities).map((draft) => draft.apiKey),
      form.fallbackDraft.apiKey,
    ];
  }

  async function save(event: React.FormEvent) {
    event.preventDefault();
    if (busyRef.current) return;
    busyRef.current = true;
    setSaving(true);
    const token = snackbar.getSessionToken();
    const secrets = draftSecrets();
    const settings = settingsFromForm();
    const args: Record<string, unknown> = { settings };
    if (apiKey) args.apiKey = apiKey;
    const endpointKeys = endpointKeysFromForm();
    if (endpointKeys) args.apiKeys = endpointKeys;
    try {
      const result = await call("ai_save_settings", args);
      if (result && typeof result === "object" && result.settings) {
        applyPayload(result);
      } else if (result && typeof result === "object" && "hasKey" in result) {
        clearDraftKeys();
        setData((current) =>
          current ? { ...current, hasKey: Boolean(result.hasKey) } : current,
        );
      } else if (apiKey) {
        setData((current) =>
          current ? { ...current, hasKey: true } : current,
        );
      }
      setApiKey("");
      clearDraftKeys();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success("Configurações de IA salvas.", {
          key: "ai.settings.save",
        });
      }
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          safeMessage(
            errText(e),
            "Não foi possível salvar as configurações de IA.",
            secrets,
          ),
          { key: "ai.settings.save" },
        );
      }
    } finally {
      setSaving(false);
      busyRef.current = false;
    }
  }

  async function clearKey() {
    if (busyRef.current) return;
    busyRef.current = true;
    setClearing(true);
    const token = snackbar.getSessionToken();
    const secrets = draftSecrets();
    try {
      const result = await call("ai_clear_key");
      if (result && typeof result === "object" && result.settings) {
        applyPayload({
          ...result,
          hasKey: Boolean(result.hasKey ?? false),
        });
      } else {
        setData((current) =>
          current ? { ...current, hasKey: false } : current,
        );
      }
      setApiKey("");
      clearDraftKeys();
      if (snackbar.isSessionCurrent(token)) {
        snackbar.success(
          "Chave esquecida: removida do cofre do sistema operacional e da memória desta sessão.",
          { key: "ai.key.remove" },
        );
      }
    } catch (e) {
      if (snackbar.isSessionCurrent(token)) {
        snackbar.error(
          safeMessage(
            errText(e),
            "Não foi possível esquecer a chave.",
            secrets,
          ),
          { key: "ai.key.remove" },
        );
      }
    } finally {
      setClearing(false);
      busyRef.current = false;
    }
  }

  async function testConnection() {
    if (busyRef.current) return;
    busyRef.current = true;
    setTesting(true);
    const token = snackbar.getSessionToken();
    const secrets = draftSecrets();
    const notifyError = (message: string) => {
      if (!snackbar.isSessionCurrent(token)) return;
      snackbar.error(message, {
        key: "ai.connection",
        action: {
          label: "Tentar novamente",
          onClick: () => void testConnectionRef.current?.(),
        },
      });
    };
    try {
      const args: Record<string, unknown> = { settings: settingsFromForm() };
      if (apiKey) args.apiKey = apiKey;
      const result = await call("ai_test_connection", args);
      const ok = Boolean(result?.ok);
      const message = safeMessage(
        String(result?.message || ""),
        ok ? "Conexão funcionando." : "Conexão não respondeu como esperado.",
        secrets,
      );
      if (!snackbar.isSessionCurrent(token)) return;
      if (ok) {
        snackbar.success(message, { key: "ai.connection" });
      } else {
        notifyError(message);
      }
    } catch (e) {
      notifyError(
        safeMessage(
          errText(e),
          "Conexão não respondeu como esperado.",
          secrets,
        ),
      );
    } finally {
      setTesting(false);
      busyRef.current = false;
    }
  }

  testConnectionRef.current = testConnection;

  return (
    <section
      className="card settings-card ai-settings"
      aria-label="Inteligência artificial"
    >
      <div className="panel-head">
        <div>
          <h2>Inteligência artificial</h2>
          <p className="subtitle">
            Provedor, chave (cofre do sistema operacional quando
            disponível) e modo de privacidade do assistente financeiro.
            Chaves nunca são gravadas no banco ou no backup.
          </p>
        </div>
        <span className="metric-icon" aria-hidden="true">
          <KeyRound size={16} />
        </span>
      </div>

      {loading ? (
        <p role="status">Carregando configurações de IA…</p>
      ) : (
        <>
          {error && (
            <Alert
              variant="error"
              message={error}
              action={{ label: "Tentar novamente", onClick: () => void load() }}
              onDismiss={() => setError("")}
              dismissLabel="Fechar mensagem de erro"
            />
          )}

          <form onSubmit={save} noValidate={false}>
            <div className="form-grid">
              <label className="field" htmlFor={ids.provider}>
                <span>Provedor</span>
                <select
                  id={ids.provider}
                  value={form.provider}
                  onChange={(e) => handleProvider(e.target.value)}
                >
                  {!presets.some((p) => p.id === form.provider) && (
                    <option value={form.provider}>{form.provider}</option>
                  )}
                  {presets.map((preset) => (
                    <option key={preset.id} value={preset.id}>
                      {preset.name}
                    </option>
                  ))}
                </select>
              </label>

              <label className="field" htmlFor={ids.protocol}>
                <span>Protocolo</span>
                <select
                  id={ids.protocol}
                  value={form.protocol}
                  onChange={(e) =>
                    setForm((current) => ({
                      ...current,
                      protocol: e.target.value,
                    }))
                  }
                >
                  {protocolOptions.map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label}
                    </option>
                  ))}
                </select>
              </label>

              <label className="field field--full" htmlFor={ids.baseUrl}>
                <span>URL base</span>
                <input
                  id={ids.baseUrl}
                  type="text"
                  inputMode="url"
                  autoComplete="off"
                  value={form.baseUrl}
                  onChange={(e) =>
                    setForm((current) => ({
                      ...current,
                      baseUrl: e.target.value,
                    }))
                  }
                  placeholder="https://…"
                />
              </label>

              <label className="field" htmlFor={ids.model}>
                <span>Modelo</span>
                <input
                  id={ids.model}
                  type="text"
                  autoComplete="off"
                  value={form.model}
                  onChange={(e) =>
                    setForm((current) => ({
                      ...current,
                      model: e.target.value,
                    }))
                  }
                  placeholder="Nome do modelo do provedor"
                />
              </label>

              <div className="field">
                <label htmlFor={ids.apiKey}>
                  <span>Chave de API</span>
                </label>
                <input
                  id={ids.apiKey}
                  type="password"
                  aria-label="Chave de API"
                  autoComplete="off"
                  value={apiKey}
                  onChange={(e) => setApiKey(e.target.value)}
                  placeholder={
                    hasKey
                      ? keyStorePersistent
                        ? "Chave já configurada no cofre do SO — informe outra para substituir"
                        : "Chave já configurada nesta sessão — informe outra para substituir"
                      : "Cole a chave do provedor"
                  }
                />
                <span className="field-hint">
                  {keyStorePersistent
                    ? "A chave é guardada no cofre do sistema operacional e sobrevive ao bloqueio/desbloqueio. Nunca é gravada no banco, no backup, em arquivo ou em logs. Informe uma nova chave e salve para substituir; “Esquecer chave” remove do cofre."
                    : keyStore && !keyStore.available
                      ? "Cofre do sistema operacional indisponível: a chave fica apenas na memória desta sessão e será pedida de novo ao bloquear. Nunca é gravada no banco, no backup ou em logs."
                      : "A chave fica somente na memória desta sessão e nunca é gravada no banco, no backup ou em arquivo. Informe uma nova chave e salve para substituir a atual."}
                </span>
              </div>
            </div>

            {selectedPreset?.note && (
              <p className="field-hint">{selectedPreset.note}</p>
            )}
            <div className="ai-settings-badges" aria-label="Estado do provedor">
              {selectedPreset?.requiresKey ? (
                <Badge tone="warning">Exige chave</Badge>
              ) : (
                <Badge tone="neutral">Não exige chave</Badge>
              )}
              {selectedPreset?.local && (
                <Badge tone="info">Provedor local</Badge>
              )}
              {hasKey ? (
                <Badge tone="positive">
                  {keyStorePersistent
                    ? "Chave no cofre do SO"
                    : "Chave nesta sessão"}
                </Badge>
              ) : (
                <Badge tone="neutral">Sem chave nesta sessão</Badge>
              )}
              {keyStore && keyStorePersistent && (
                <Badge tone="info">Cofre do SO disponível</Badge>
              )}
            </div>

            {keyStore && !keyStore.available && (
              <Alert
                variant="warning"
                role="status"
                message={
                  keyStore.warning ||
                  "Cofre do sistema operacional indisponível: a chave fica apenas na memória desta sessão e será pedida de novo ao bloquear."
                }
              />
            )}

            <fieldset className="ai-settings-section">
              <legend className="form-section-title">
                Consumo mensal e limite
              </legend>
              {usage ? (
                <>
                  <div className="ai-usage-grid">
                    <div className="ai-usage-stat">
                      <span className="ai-usage-label">Mês</span>
                      <strong>{formatMonth(usage.month)}</strong>
                      <small>{usage.month}</small>
                    </div>
                    <div className="ai-usage-stat">
                      <span className="ai-usage-label">Chamadas</span>
                      <strong>{formatCount(usage.calls)}</strong>
                    </div>
                    <div className="ai-usage-stat">
                      <span className="ai-usage-label">
                        Tokens (entrada/saída)
                      </span>
                      <strong>
                        {formatCount(usage.inputTokens)}/
                        {formatCount(usage.outputTokens)}
                      </strong>
                    </div>
                    <div className="ai-usage-stat">
                      <span className="ai-usage-label">
                        Custo estimado
                      </span>
                      <strong>{formatUsd(usage.costUsd)}</strong>
                      <small>
                        Limite:{" "}
                        {usage.limitUsd > 0
                          ? formatUsd(usage.limitUsd)
                          : "sem limite"}
                      </small>
                    </div>
                  </div>
                  {usage.limitUsd > 0 && (
                    <ProgressBar
                      value={usage.costUsdMicros}
                      max={Math.round(usage.limitUsd * 1_000_000)}
                      label="Consumo mensal de IA em USD"
                      tone={
                        usage.blocked
                          ? "negative"
                          : usage.costUsdMicros >=
                              Math.round(usage.limitUsd * 1_000_000) * 0.8
                            ? "warning"
                            : "positive"
                      }
                    />
                  )}
                  {usage.blocked && (
                    <Alert
                      variant="warning"
                      message={
                        <>
                          Limite mensal de IA atingido: consumo estimado de{" "}
                          {formatUsd(usage.costUsd)} em {usage.month} (limite
                          de {formatUsd(usage.limitUsd)}). Novas chamadas são
                          bloqueadas — aumente o limite mensal abaixo e salve
                          para continuar.
                        </>
                      }
                    />
                  )}
                  {usage.estimatedCalls > 0 && (
                    <p className="field-hint">
                      {formatCount(usage.estimatedCalls)} chamada(s) tiveram
                      tokens estimados e/ou preço desconhecido: o custo
                      exibido pode estar subestimado para esses modelos.
                    </p>
                  )}
                  {form.pricingOverrides?.length ? (
                    <p className="field-hint">
                      {form.pricingOverrides.length} preço(s) personalizado(s)
                      de modelo configurado(s) são preservados ao salvar.
                    </p>
                  ) : null}
                </>
              ) : (
                <p className="muted">
                  Consumo do mês indisponível nesta sessão.
                </p>
              )}
              <div className="form-grid">
                <label className="field" htmlFor={ids.monthlyLimit}>
                  <span>Limite mensal (USD)</span>
                  <NumericInput
                    id={ids.monthlyLimit}
                    aria-label="Limite mensal (USD)"
                    format="money"
                    currency="USD"
                    min="0"
                    step="0.01"
                    value={form.monthlyLimitUsd}
                    onChange={(value) =>
                      setForm((current) => ({
                        ...current,
                        monthlyLimitUsd: value,
                      }))
                    }
                  />
                  <span className="field-hint">
                    0 = sem limite. Ao atingir o valor, novas chamadas de IA
                    são bloqueadas até você aumentá-lo ou o mês virar.
                  </span>
                </label>
              </div>
            </fieldset>

            <fieldset className="ai-settings-section">
              <legend className="form-section-title">
                Modelo por atividade
              </legend>
              <p className="field-hint">
                Cada atividade pode usar provedor/modelo próprios; campo
                vazio herda o provedor principal acima. Trocar o modelo de
                uma atividade não altera o das outras.
              </p>
              {activityList.map((activity) => {
                const draft =
                  form.activities[activity.id] ??
                  draftFromOverride(null);
                const protocolOptions = PROTOCOL_OPTIONS.some(
                  (o) => o.value === draft.protocol,
                )
                  ? PROTOCOL_OPTIONS
                  : [
                      ...PROTOCOL_OPTIONS,
                      {
                        value: draft.protocol,
                        label: draft.protocol || "Protocolo",
                      },
                    ];
                const effectiveKeyId = endpointKeyId(
                  draft.provider.trim() || form.provider,
                  draft.baseUrl.trim() || form.baseUrl,
                );
                const activityHasKey = Boolean(
                  data?.keys?.[effectiveKeyId],
                );
                const baseId = `${uid}-activity-${activity.id}`;
                return (
                  <div key={activity.id} className="ai-activity-card">
                    <div className="ai-activity-head">
                      <div>
                        <h3>{activity.label}</h3>
                        {activity.description && (
                          <p className="field-hint">{activity.description}</p>
                        )}
                      </div>
                      <label className="ai-activity-toggle">
                        <input
                          type="checkbox"
                          aria-label={`Configuração própria para ${activity.label}`}
                          checked={draft.custom}
                          onChange={(e) =>
                            updateActivity(activity.id, {
                              custom: e.target.checked,
                            })
                          }
                        />
                        <span>Configuração própria</span>
                      </label>
                    </div>
                    {!draft.custom ? (
                      <p className="field-hint">
                        Herda o provedor principal ({form.provider} ·{" "}
                        {form.model || "modelo não definido"}).
                      </p>
                    ) : (
                      <>
                        <div className="form-grid">
                          <label className="field" htmlFor={`${baseId}-provider`}>
                            <span>Provedor</span>
                            <select
                              id={`${baseId}-provider`}
                              aria-label={`${activity.label} — provedor`}
                              value={draft.provider}
                              onChange={(e) =>
                                handleActivityProvider(
                                  activity.id,
                                  e.target.value,
                                )
                              }
                            >
                              {!draft.provider && (
                                <option value="">
                                  Herdado ({form.provider})
                                </option>
                              )}
                              {draft.provider &&
                                !presets.some(
                                  (p) => p.id === draft.provider,
                                ) && (
                                  <option value={draft.provider}>
                                    {draft.provider}
                                  </option>
                                )}
                              {presets.map((preset) => (
                                <option key={preset.id} value={preset.id}>
                                  {preset.name}
                                </option>
                              ))}
                            </select>
                          </label>
                          <label className="field" htmlFor={`${baseId}-protocol`}>
                            <span>Protocolo</span>
                            <select
                              id={`${baseId}-protocol`}
                              aria-label={`${activity.label} — protocolo`}
                              value={draft.protocol}
                              onChange={(e) =>
                                updateActivity(activity.id, {
                                  protocol: e.target.value,
                                })
                              }
                            >
                              {!draft.protocol && (
                                <option value="">
                                  Herdado ({form.protocol})
                                </option>
                              )}
                              {protocolOptions.map((option) => (
                                <option key={option.value} value={option.value}>
                                  {option.label}
                                </option>
                              ))}
                            </select>
                          </label>
                          <label
                            className="field field--full"
                            htmlFor={`${baseId}-base-url`}
                          >
                            <span>URL base</span>
                            <input
                              id={`${baseId}-base-url`}
                              aria-label={`${activity.label} — URL base`}
                              type="text"
                              inputMode="url"
                              autoComplete="off"
                              value={draft.baseUrl}
                              placeholder={form.baseUrl || "https://…"}
                              onChange={(e) =>
                                updateActivity(activity.id, {
                                  baseUrl: e.target.value,
                                })
                              }
                            />
                          </label>
                          <label className="field" htmlFor={`${baseId}-model`}>
                            <span>Modelo</span>
                            <input
                              id={`${baseId}-model`}
                              aria-label={`${activity.label} — modelo`}
                              type="text"
                              autoComplete="off"
                              value={draft.model}
                              placeholder={form.model || "Modelo herdado"}
                              onChange={(e) =>
                                updateActivity(activity.id, {
                                  model: e.target.value,
                                })
                              }
                            />
                          </label>
                          <label
                            className="field"
                            htmlFor={`${baseId}-privacy`}
                          >
                            <span>Privacidade</span>
                            <select
                              id={`${baseId}-privacy`}
                              aria-label={`${activity.label} — privacidade`}
                              value={draft.privacyMode}
                              onChange={(e) =>
                                updateActivity(activity.id, {
                                  privacyMode: e.target.value,
                                })
                              }
                            >
                              <option value="">
                                Herdado ({form.privacyMode})
                              </option>
                              {privacyModes.map((mode) => (
                                <option key={mode.id} value={mode.id}>
                                  {mode.label}
                                </option>
                              ))}
                            </select>
                          </label>
                          <label
                            className="field"
                            htmlFor={`${baseId}-temperature`}
                          >
                            <span>Temperatura</span>
                            <NumericInput
                              id={`${baseId}-temperature`}
                              aria-label={`${activity.label} — temperatura`}
                              format="decimal"
                              step="0.1"
                              min="0"
                              max="2"
                              value={draft.temperature}
                              placeholder={form.temperature || undefined}
                              onChange={(value) =>
                                updateActivity(activity.id, {
                                  temperature: value,
                                })
                              }
                            />
                          </label>
                          <label
                            className="field"
                            htmlFor={`${baseId}-max-tokens`}
                          >
                            <span>Máximo de tokens</span>
                            <NumericInput
                              id={`${baseId}-max-tokens`}
                              aria-label={`${activity.label} — máximo de tokens`}
                              format="integer"
                              min="1"
                              step="1"
                              value={draft.maxTokens}
                              placeholder={form.maxTokens || undefined}
                              onChange={(value) =>
                                updateActivity(activity.id, {
                                  maxTokens: value,
                                })
                              }
                            />
                          </label>
                          <div className="field">
                            <label htmlFor={`${baseId}-api-key`}>
                              <span>Chave desta atividade (opcional)</span>
                            </label>
                            <input
                              id={`${baseId}-api-key`}
                              aria-label={`${activity.label} — chave de API`}
                              type="password"
                              autoComplete="off"
                              value={draft.apiKey}
                              placeholder={
                                activityHasKey
                                  ? "Chave já configurada para este endpoint"
                                  : "Chave somente se o provedor exigir outra"
                              }
                              onChange={(e) =>
                                updateActivity(activity.id, {
                                  apiKey: e.target.value,
                                })
                              }
                            />
                            {activityHasKey && (
                              <span className="field-hint">
                                Chave configurada para este endpoint.
                              </span>
                            )}
                          </div>
                        </div>
                        <label className="ai-activity-local">
                          <input
                            type="checkbox"
                            aria-label={`${activity.label} — exigir provedor local`}
                            checked={draft.localOnly}
                            onChange={(e) =>
                              updateActivity(activity.id, {
                                localOnly: e.target.checked,
                              })
                            }
                          />
                          <span>
                            Exigir provedor local (loopback) para esta
                            atividade
                          </span>
                        </label>
                        {draft.localOnly && (
                          <p className="field-hint">
                            O endpoint resolvido desta atividade precisa ser
                            loopback; configuração externa é recusada ao
                            salvar.
                          </p>
                        )}
                      </>
                    )}
                  </div>
                );
              })}
            </fieldset>

            <fieldset className="ai-settings-section">
              <legend className="form-section-title">
                Provedor alternativo (fallback)
              </legend>
              <p className="field-hint">
                O fallback só atua em falha transitória do provedor
                principal (timeout, conexão, HTTP 408/429/5xx). Ele nunca
                é acionado em erro de chave/autenticação (401/403),
                configuração, consentimento, privacidade ou limite
                mensal — e um fallback externo exige nova aprovação,
                porque a anterior era para outro provedor/modelo.
              </p>
              <label className="ai-activity-toggle">
                <input
                  type="checkbox"
                  aria-label="Ativar fallback em falha transitória"
                  checked={form.fallbackDraft.enabled}
                  onChange={(e) =>
                    setForm((current) => ({
                      ...current,
                      fallbackDraft: {
                        ...current.fallbackDraft,
                        enabled: e.target.checked,
                      },
                    }))
                  }
                />
                <span>Usar provedor alternativo em falha transitória</span>
              </label>
              {form.fallbackDraft.enabled && (
                <>
                  <div className="form-grid">
                    <label className="field" htmlFor={`${uid}-fallback-provider`}>
                      <span>Provedor do fallback</span>
                      <select
                        id={`${uid}-fallback-provider`}
                        aria-label="Fallback — provedor"
                        value={form.fallbackDraft.provider}
                        onChange={(e) => handleFallbackProvider(e.target.value)}
                      >
                        {!presets.some(
                          (p) => p.id === form.fallbackDraft.provider,
                        ) && (
                          <option value={form.fallbackDraft.provider}>
                            {form.fallbackDraft.provider}
                          </option>
                        )}
                        {presets.map((preset) => (
                          <option key={preset.id} value={preset.id}>
                            {preset.name}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="field" htmlFor={`${uid}-fallback-protocol`}>
                      <span>Protocolo do fallback</span>
                      <select
                        id={`${uid}-fallback-protocol`}
                        aria-label="Fallback — protocolo"
                        value={form.fallbackDraft.protocol}
                        onChange={(e) =>
                          setForm((current) => ({
                            ...current,
                            fallbackDraft: {
                              ...current.fallbackDraft,
                              protocol: e.target.value,
                            },
                          }))
                        }
                      >
                        {(PROTOCOL_OPTIONS.some(
                          (o) => o.value === form.fallbackDraft.protocol,
                        )
                          ? PROTOCOL_OPTIONS
                          : [
                              ...PROTOCOL_OPTIONS,
                              {
                                value: form.fallbackDraft.protocol,
                                label:
                                  form.fallbackDraft.protocol || "Protocolo",
                              },
                            ]
                        ).map((option) => (
                          <option key={option.value} value={option.value}>
                            {option.label}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label
                      className="field field--full"
                      htmlFor={`${uid}-fallback-base-url`}
                    >
                      <span>URL base do fallback</span>
                      <input
                        id={`${uid}-fallback-base-url`}
                        aria-label="Fallback — URL base"
                        type="text"
                        inputMode="url"
                        autoComplete="off"
                        value={form.fallbackDraft.baseUrl}
                        placeholder="https://…"
                        onChange={(e) =>
                          setForm((current) => ({
                            ...current,
                            fallbackDraft: {
                              ...current.fallbackDraft,
                              baseUrl: e.target.value,
                            },
                          }))
                        }
                      />
                    </label>
                    <label className="field" htmlFor={`${uid}-fallback-model`}>
                      <span>Modelo do fallback</span>
                      <input
                        id={`${uid}-fallback-model`}
                        aria-label="Fallback — modelo"
                        type="text"
                        autoComplete="off"
                        value={form.fallbackDraft.model}
                        onChange={(e) =>
                          setForm((current) => ({
                            ...current,
                            fallbackDraft: {
                              ...current.fallbackDraft,
                              model: e.target.value,
                            },
                          }))
                        }
                      />
                    </label>
                    <label
                      className="field"
                      htmlFor={`${uid}-fallback-temperature`}
                    >
                      <span>Temperatura (opcional)</span>
                      <NumericInput
                        id={`${uid}-fallback-temperature`}
                        aria-label="Fallback — temperatura"
                        format="decimal"
                        step="0.1"
                        min="0"
                        max="2"
                        value={form.fallbackDraft.temperature}
                        onChange={(value) =>
                          setForm((current) => ({
                            ...current,
                            fallbackDraft: {
                              ...current.fallbackDraft,
                              temperature: value,
                            },
                          }))
                        }
                      />
                    </label>
                    <label
                      className="field"
                      htmlFor={`${uid}-fallback-max-tokens`}
                    >
                      <span>Máx. de tokens (opcional)</span>
                      <NumericInput
                        id={`${uid}-fallback-max-tokens`}
                        aria-label="Fallback — máximo de tokens"
                        format="integer"
                        min="1"
                        step="1"
                        value={form.fallbackDraft.maxTokens}
                        onChange={(value) =>
                          setForm((current) => ({
                            ...current,
                            fallbackDraft: {
                              ...current.fallbackDraft,
                              maxTokens: value,
                            },
                          }))
                        }
                      />
                    </label>
                    <div className="field">
                      <label htmlFor={`${uid}-fallback-api-key`}>
                        <span>Chave do fallback (opcional)</span>
                      </label>
                      <input
                        id={`${uid}-fallback-api-key`}
                        aria-label="Fallback — chave de API"
                        type="password"
                        autoComplete="off"
                        value={form.fallbackDraft.apiKey}
                        placeholder="Chave somente se o fallback exigir outra"
                        onChange={(e) =>
                          setForm((current) => ({
                            ...current,
                            fallbackDraft: {
                              ...current.fallbackDraft,
                              apiKey: e.target.value,
                            },
                          }))
                        }
                      />
                      {data?.keys?.[
                        endpointKeyId(
                          form.fallbackDraft.provider,
                          form.fallbackDraft.baseUrl,
                        )
                      ] && (
                        <span className="field-hint">
                          Chave configurada para este endpoint.
                        </span>
                      )}
                    </div>
                  </div>
                  <button
                    type="button"
                    className="button secondary small"
                    onClick={() =>
                      setForm((current) => ({
                        ...current,
                        fallbackDraft: {
                          ...current.fallbackDraft,
                          enabled: false,
                          apiKey: "",
                        },
                      }))
                    }
                  >
                    Limpar fallback
                  </button>
                </>
              )}
            </fieldset>

            <fieldset className="ai-privacy-fieldset">
              <legend className="form-section-title">
                Modo de privacidade
              </legend>
              <div className="ai-privacy-options">
                {privacyModes.map((mode) => (
                  <label key={mode.id} className="ai-privacy-card">
                    <input
                      type="radio"
                      name="ai-privacy-mode"
                      aria-label={mode.label}
                      value={mode.id}
                      checked={form.privacyMode === mode.id}
                      onChange={() => handlePrivacyMode(mode.id)}
                    />
                    <span className="ai-privacy-card-copy">
                      <strong>{mode.label}</strong>
                      <small>{mode.description}</small>
                    </span>
                  </label>
                ))}
              </div>

              {form.privacyMode === "custom" && (
                <div className="ai-tools">
                  <h3>Ferramentas permitidas</h3>
                  <p className="field-hint">
                    No modo personalizado, o assistente só poderá usar as
                    ferramentas marcadas abaixo.
                  </p>
                  {tools.length ? (
                    <div className="ai-tools-grid">
                      {tools.map((tool) => (
                        <label key={tool.name} className="ai-tool-option">
                          <input
                            type="checkbox"
                            aria-label={tool.name}
                            checked={(form.allowedTools ?? []).includes(
                              tool.name,
                            )}
                            onChange={(e) =>
                              toggleTool(tool.name, e.target.checked)
                            }
                          />
                          <span className="ai-tool-option-copy">
                            <strong>{tool.name}</strong>
                            <small>{tool.description}</small>
                          </span>
                        </label>
                      ))}
                    </div>
                  ) : (
                    <p className="muted">
                      Nenhuma ferramenta disponível retornada pelo provedor.
                    </p>
                  )}
                </div>
              )}
            </fieldset>

            <div className="form-grid form-grid--three">
              <label className="field" htmlFor={ids.temperature}>
                <span>Temperatura</span>
                <NumericInput
                  id={ids.temperature}
                  format="decimal"
                  step="0.1"
                  min="0"
                  max="2"
                  value={form.temperature}
                  onChange={(value) =>
                    setForm((current) => ({
                      ...current,
                      temperature: value,
                    }))
                  }
                />
              </label>
              <label className="field" htmlFor={ids.maxTokens}>
                <span>Máximo de tokens</span>
                <NumericInput
                  id={ids.maxTokens}
                  format="integer"
                  min="1"
                  step="1"
                  value={form.maxTokens}
                  onChange={(value) =>
                    setForm((current) => ({
                      ...current,
                      maxTokens: value,
                    }))
                  }
                />
              </label>
            </div>

            <fieldset className="ai-settings-section">
              <legend className="form-section-title">
                Relatórios proativos
              </legend>
              <p className="field-hint">
                A revisão mensal vence no dia configurado do mês seguinte
                ao período revisado. O agendamento é aplicado pelo
                backend; nenhuma rede é necessária para gerá-la.
              </p>
              <label className="ai-activity-toggle">
                <input
                  type="checkbox"
                  aria-label="Ativar revisão mensal automática"
                  checked={form.reportEnabled}
                  onChange={(e) =>
                    setForm((current) => ({
                      ...current,
                      reportEnabled: e.target.checked,
                    }))
                  }
                />
                <span>Gerar revisão mensal automaticamente</span>
              </label>
              <div className="form-grid">
                <div className="field">
                  <label htmlFor={`${uid}-report-frequency`}>
                    <span>Periodicidade</span>
                  </label>
                  <select
                    id={`${uid}-report-frequency`}
                    aria-label="Periodicidade dos relatórios"
                    value="monthly"
                    disabled
                  >
                    <option value="monthly">Mensal</option>
                  </select>
                </div>
                <label className="field" htmlFor={`${uid}-report-day`}>
                  <span>Dia do mês (1–28)</span>
                  <NumericInput
                    id={`${uid}-report-day`}
                    aria-label="Dia do relatório mensal"
                    format="integer"
                    min="1"
                    max="28"
                    step="1"
                    value={form.reportDayOfMonth}
                    onChange={(value) =>
                      setForm((current) => ({
                        ...current,
                        reportDayOfMonth: value,
                      }))
                    }
                  />
                  <span className="field-hint">
                    Entre 1 e 28, para valer também em fevereiro.
                  </span>
                </label>
              </div>
            </fieldset>

            <div className="ai-warning" role="note">
              <ShieldCheck size={16} aria-hidden="true" />
              <ul>
                <li>
                  Provedores externos só recebem dados após você revisar a
                  prévia e aprovar o envio.
                </li>
                <li>
                  A chave fica no cofre do sistema operacional quando
                  disponível (sobrevive ao bloqueio); sem cofre, fica só
                  na memória da sessão. Nunca entra no banco nem no
                  backup.
                </li>
                <li>
                  O modo local só aceita endereços loopback (localhost,
                  127.0.0.1 ou ::1).
                </li>
                <li>
                  O assistente consulta e explica; ele não altera dados
                  financeiros.
                </li>
                <li>
                  Ao atingir o limite mensal, novas chamadas de IA são
                  bloqueadas até você aumentar o limite ou o mês virar.
                </li>
              </ul>
            </div>

            <div className="settings-actions">
              <button type="submit" className="button" disabled={busy}>
                {saving && (
                  <LoaderCircle
                    className="icon-spin"
                    size={16}
                    aria-hidden="true"
                  />
                )}
                Salvar configurações
              </button>
              <button
                type="button"
                className="button secondary"
                disabled={busy}
                onClick={() => void testConnection()}
              >
                {testing ? (
                  <>
                    <LoaderCircle
                      className="icon-spin"
                      size={16}
                      aria-hidden="true"
                    />
                    Testando conexão...
                  </>
                ) : (
                  "Testar conexão"
                )}
              </button>
              <button
                type="button"
                className="button secondary"
                disabled={busy}
                onClick={() => void clearKey()}
              >
                {clearing && (
                  <LoaderCircle
                    className="icon-spin"
                    size={16}
                    aria-hidden="true"
                  />
                )}
                Esquecer chave
              </button>
            </div>
          </form>
        </>
      )}
    </section>
  );
}

export default AiSettings;
