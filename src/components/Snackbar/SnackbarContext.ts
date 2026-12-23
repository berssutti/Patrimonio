import { createContext } from "react";
import type { SnackbarAction, SnackbarVariant } from "./Snackbar";

export type SnackbarPriority = "normal" | "high";

export type SnackbarOptions = {
  /** Padrão: `info`. */
  variant?: SnackbarVariant;
  /**
   * Tempo em milissegundos. `null` mantém a notificação visível até ser
   * fechada (persistente; padrão de `error`). Quando omitido, usa a duração
   * padrão da variante (sucesso 4s, informação 5s, atenção 8s, erro
   * persistente). Valores <= 0 ou não finitos são tratados como `null`.
   */
  duration?: number | null;
  action?: SnackbarAction;
  /** Padrão: `true` no modo global. */
  dismissible?: boolean;
  /**
   * Identidade da operação (ex.: `"save-transaction"`, `"import-step-2"`).
   * Nova notificação com a mesma `key` substitui a existente — visível ou
   * na fila, inclusive erro persistente — atualizando mensagem, variante,
   * ação, duração e prioridade, preservando o `id` retornado antes.
   * Sem `key`, deduplicação é por variante+mensagem.
   */
  key?: string;
  /**
   * Padrão: `high` para variante `error`, `normal` para as demais.
   * Alta entra antes das normais já filas (FIFO dentro da prioridade).
   */
  priority?: SnackbarPriority;
};

export type SnackbarClearOptions = {
  /**
   * `true` remove atual+fila imediatamente, sem animação de saída.
   * Padrão (`false`): saída animada da atual e descarte da fila.
   */
  immediate?: boolean;
};

export type SnackbarApi = {
  /** Exibe uma notificação global e retorna o identificador válido. */
  show: (message: string, options?: SnackbarOptions) => string;
  success: (message: string, options?: SnackbarOptions) => string;
  error: (message: string, options?: SnackbarOptions) => string;
  warning: (message: string, options?: SnackbarOptions) => string;
  info: (message: string, options?: SnackbarOptions) => string;
  /**
   * Fecha a notificação pelo identificador (ou remove a entrada da fila).
   * Sem identificador, fecha a atual (animado) e limpa a fila.
   */
  dismiss: (id?: string) => void;
  /**
   * Limpa atual+fila. Sem opções equivale a `dismiss()`; com
   * `{ immediate: true }` remove tudo sincronamente, sem saída animada.
   */
  clear: (options?: SnackbarClearOptions) => void;
  /**
   * Epoch da sessão atual (bloqueio/perfil/espaço/restauração).
   * Capture antes de um `await` e confira com `isSessionCurrent` antes
   * de notificar ao retornar.
   */
  getSessionToken: () => number;
  isSessionCurrent: (token: number) => boolean;
  /**
   * Avança a época, limpa atual+fila imediatamente (callbacks pendentes
   * de notificações antigas deixam de ser exibidos) e retorna o novo token.
   * Quem controla o momento é o App (bloqueio, troca de perfil/espaço,
   * restauração) — o provider nunca limpa sozinho ao desmontar modal/rota.
   */
  invalidateSession: () => number;
};

export const SnackbarContext = createContext<SnackbarApi | null>(null);
