import React from "react";
import {
  FeedbackBase,
  type FeedbackAction,
  type FeedbackVariant,
} from "../Feedback";

export type SnackbarVariant = FeedbackVariant;
export type SnackbarAction = FeedbackAction;

export const SNACKBAR_DEFAULT_DURATIONS: Record<SnackbarVariant, number | null> =
  {
    success: 4000,
    info: 5000,
    warning: 8000,
    error: null,
  };

export const SNACKBAR_EXIT_MS = 150;

/**
 * Tempo de reexibição de uma notificação persistente (duração `null`) que
 * volta à frente quando ainda há itens na fila. Ao fim desse tempo ela é
 * novamente rebaixada para pendente (e contada no indicador), em vez de
 * travar a fila. Quando a fila esvazia, a persistente volta a ficar até
 * ser fechada/substituída/preemptada por nova notificação.
 */
export const SNACKBAR_RESURFACE_MS = 5000;

export type SnackbarProps = {
  /** Mensagem exibida. */
  message: React.ReactNode;
  variant?: SnackbarVariant;
  /**
   * `inline` acompanha o conteúdo da seção (delegação para a base do Alert,
   * mantida por compatibilidade — prefira `<Alert>` em código novo);
   * `global` é flutuante e reservado ao SnackbarProvider.
   */
  mode?: "inline" | "global";
  /** Ação opcional, por exemplo "Desfazer" ou "Tentar novamente". */
  action?: SnackbarAction;
  /** Quando informado, exibe o botão de fechar. */
  onDismiss?: () => void;
  dismissLabel?: string;
  /** Usado pelo provider durante a animação de saída. */
  leaving?: boolean;
  className?: string;
  onPointerEnter?: React.PointerEventHandler<HTMLDivElement>;
  onPointerLeave?: React.PointerEventHandler<HTMLDivElement>;
  onFocus?: React.FocusEventHandler<HTMLDivElement>;
  onBlur?: React.FocusEventHandler<HTMLDivElement>;
};

/**
 * Compatibilidade: o modo `inline` delega para a mesma base visual do
 * Alert contextual; o modo `global` é renderizado pelo SnackbarProvider.
 * Código novo deve usar `<Alert>` para contextual e `useSnackbar()` para
 * feedback global.
 */
export function Snackbar({
  message,
  variant = "info",
  mode = "inline",
  action,
  onDismiss,
  dismissLabel,
  leaving = false,
  className,
  onPointerEnter,
  onPointerLeave,
  onFocus,
  onBlur,
}: SnackbarProps) {
  return (
    <FeedbackBase
      mode={mode}
      variant={variant}
      message={message}
      action={action}
      onDismiss={onDismiss}
      dismissLabel={dismissLabel}
      leaving={leaving}
      className={className}
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
      onFocus={onFocus}
      onBlur={onBlur}
    />
  );
}
