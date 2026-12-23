import {
  FeedbackBase,
  type FeedbackAction,
  type FeedbackBaseProps,
  type FeedbackVariant,
} from "../Feedback";

export type AlertVariant = FeedbackVariant;
export type AlertAction = FeedbackAction;

export type AlertProps = {
  variant?: FeedbackVariant;
  /** Mensagem (preferencial para textos simples e compatibilidade). */
  message?: React.ReactNode;
  /** Alternativa JSX à prop `message` (listas, links, trechos ricos). */
  children?: React.ReactNode;
  action?: FeedbackAction;
  onDismiss?: () => void;
  dismissLabel?: string;
  /**
   * Papel customizado para preservar semântica de avisos existentes ao
   * migrar `<div className="alert" role="note|alert|status">` manuais.
   * Padrão: error → `alert`, demais → `status`.
   */
  role?: FeedbackBaseProps["role"];
  className?: string;
};

/**
 * Alerta contextual persistente: vive no fluxo da seção, sem temporizador,
 * sem portal e sem fila. Use para erros/avisos ligados ao conteúdo visível
 * (formulários, painéis, resultados de uma ação na própria tela).
 *
 * Para feedback global de operações concluídas em qualquer tela, use
 * `useSnackbar()` (ver SnackbarProvider), não este componente.
 */
export function Alert({
  variant = "info",
  message,
  children,
  action,
  onDismiss,
  dismissLabel,
  role,
  className,
}: AlertProps) {
  return (
    <FeedbackBase
      mode="inline"
      variant={variant}
      message={message}
      action={action}
      onDismiss={onDismiss}
      dismissLabel={dismissLabel}
      role={role}
      className={className ? `alert-contextual ${className}` : "alert-contextual"}
    >
      {children}
    </FeedbackBase>
  );
}
