import React from "react";
import {
  CircleCheck,
  CircleX,
  Info,
  TriangleAlert,
  X,
  type LucideIcon,
} from "lucide-react";
import { cx } from "../../ui";

export type FeedbackVariant = "success" | "error" | "warning" | "info";

export type FeedbackAction = {
  label: string;
  onClick: () => void;
};

const VARIANT_ICON: Record<FeedbackVariant, LucideIcon> = {
  success: CircleCheck,
  error: CircleX,
  warning: TriangleAlert,
  info: Info,
};

export type FeedbackBaseProps = {
  /** Mensagem principal. `children` é alternativa para listas/JSX. */
  message?: React.ReactNode;
  children?: React.ReactNode;
  variant?: FeedbackVariant;
  /** `inline` fica no fluxo (Alert); `global` flutua (Snackbar do provider). */
  mode?: "inline" | "global";
  action?: FeedbackAction;
  /** Quando informado, exibe o botão de fechar. */
  onDismiss?: () => void;
  dismissLabel?: string;
  /** Animação de saída usada pelo SnackbarProvider. */
  leaving?: boolean;
  /**
   * Papel acessível customizado. Padrão: `alert` para error, `status` para
   * as demais variantes. Use "note" para avisos não urgentes já anunciados
   * por outro elemento e "none" para suprimir papel/live region.
   */
  role?: string;
  className?: string;
  onPointerEnter?: React.PointerEventHandler<HTMLDivElement>;
  onPointerLeave?: React.PointerEventHandler<HTMLDivElement>;
  onFocus?: React.FocusEventHandler<HTMLDivElement>;
  onBlur?: React.FocusEventHandler<HTMLDivElement>;
};

function isEmptyContent(content: React.ReactNode): boolean {
  if (content == null) return true;
  if (typeof content === "string") return content.trim() === "";
  return false;
}

/**
 * Base visual compartilhada por Alert (contextual/persistente) e Snackbar
 * (global/temporizada). Não decide tempo nem fila: isso é responsabilidade
 * do Alert (sem temporizador) e do SnackbarProvider, respectivamente.
 *
 * As classes `snackbar-*` são mantidas junto das `feedback-*` por
 * compatibilidade com o uso legado de `<Snackbar mode="inline" ... />`.
 */
export function FeedbackBase({
  message,
  children,
  variant = "info",
  mode = "inline",
  action,
  onDismiss,
  dismissLabel = "Fechar notificação",
  leaving = false,
  role,
  className,
  onPointerEnter,
  onPointerLeave,
  onFocus,
  onBlur,
}: FeedbackBaseProps) {
  const content = message ?? children;
  if (isEmptyContent(content)) return null;

  const Icon = VARIANT_ICON[variant];
  const resolvedRole = role ?? (variant === "error" ? "alert" : "status");
  const ariaLive =
    resolvedRole === "alert"
      ? "assertive"
      : resolvedRole === "status"
        ? "polite"
        : undefined;

  return (
    <div
      className={cx(
        "feedback",
        `feedback--${variant}`,
        `feedback--${mode}`,
        "snackbar",
        `snackbar--${variant}`,
        `snackbar--${mode}`,
        leaving && "feedback--leaving",
        leaving && "snackbar--leaving",
        className,
      )}
      role={resolvedRole === "none" ? undefined : resolvedRole}
      aria-live={ariaLive}
      aria-atomic={resolvedRole === "none" ? undefined : "true"}
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
      onFocus={onFocus}
      onBlur={onBlur}
    >
      <Icon
        className="feedback-icon snackbar-icon"
        size={16}
        aria-hidden="true"
      />
      <div className="feedback-message snackbar-message">{content}</div>
      {action && (
        <button
          type="button"
          className="feedback-action snackbar-action"
          onClick={action.onClick}
        >
          {action.label}
        </button>
      )}
      {onDismiss && (
        <button
          type="button"
          className="icon-button feedback-dismiss snackbar-dismiss"
          aria-label={dismissLabel}
          title="Fechar"
          onClick={onDismiss}
        >
          <X size={15} aria-hidden="true" />
        </button>
      )}
    </div>
  );
}
