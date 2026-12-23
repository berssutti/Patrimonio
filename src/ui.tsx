import React, {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { X } from "lucide-react";
import { registerModalContainer } from "./components/Snackbar/modalRegistry";

export function cx(...parts: Array<string | false | null | undefined>) {
  return parts.filter(Boolean).join(" ");
}

export function formatMoney(
  value: number | null | undefined,
  currency = "BRL",
): string {
  if (value == null || !Number.isFinite(Number(value))) return "—";
  try {
    return new Intl.NumberFormat("pt-BR", {
      style: "currency",
      currency: currency || "BRL",
    }).format(Number(value) / 100);
  } catch {
    return new Intl.NumberFormat("pt-BR", {
      style: "currency",
      currency: "BRL",
    }).format(Number(value) / 100);
  }
}

/** Formata uma data ISO (YYYY-MM-DD) para dd/mm/aaaa. */
export function formatDate(value?: string | null): string {
  if (!value) return "—";
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(value);
  return match ? `${match[3]}/${match[2]}/${match[1]}` : value;
}

const MONTHS = [
  "janeiro",
  "fevereiro",
  "março",
  "abril",
  "maio",
  "junho",
  "julho",
  "agosto",
  "setembro",
  "outubro",
  "novembro",
  "dezembro",
];

/** Formata YYYY-MM como "Março de 2026". */
export function formatMonth(value?: string | null): string {
  const match = /^(\d{4})-(\d{2})/.exec(value || "");
  if (!match) return value || "—";
  const month = MONTHS[Number(match[2]) - 1];
  if (!month) return value || "—";
  return `${month[0].toUpperCase()}${month.slice(1)} de ${match[1]}`;
}

/** Formata YYYY-MM em versão curta, ex.: "mar/2026". */
export function formatMonthShort(value?: string | null): string {
  const match = /^(\d{4})-(\d{2})/.exec(value || "");
  if (!match) return value || "—";
  const month = MONTHS[Number(match[2]) - 1];
  return month ? `${month.slice(0, 3)}/${match[1]}` : value || "—";
}

export function shiftMonth(value: string, delta: number): string {
  const match = /^(\d{4})-(\d{2})/.exec(value);
  if (!match) return value;
  const date = new Date(Number(match[1]), Number(match[2]) - 1 + delta, 1);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}`;
}

export function todayIso(): string {
  return new Date().toLocaleDateString("sv-SE");
}

export function Money({
  value,
  currency = "BRL",
  className,
  sign = false,
  emptyLabel = "—",
}: {
  value: number | null | undefined;
  currency?: string;
  className?: string;
  sign?: boolean;
  emptyLabel?: string;
}) {
  if (value == null || !Number.isFinite(Number(value))) {
    return (
      <span className={cx("money money--empty", className)}>{emptyLabel}</span>
    );
  }
  const n = Number(value);
  const formatted =
    sign && n > 0
      ? `+ ${formatMoney(n, currency)}`
      : sign && n < 0
        ? `− ${formatMoney(Math.abs(n), currency)}`
        : formatMoney(n, currency);
  return (
    <span className={cx("money", className)} data-sensitive>
      {formatted}
    </span>
  );
}

const FOCUSABLE =
  'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function Modal({
  title,
  onClose,
  children,
  size = "md",
  className,
}: {
  title: React.ReactNode;
  onClose: () => void;
  children: React.ReactNode;
  size?: "sm" | "md" | "lg";
  className?: string;
}) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    // Registra o `.modal-bg` (pai do diálogo): o SnackbarProvider portaliza
    // a notificação global ali para ela participar da contenção de foco
    // sem sair do fundo do modal. O foco inicial continua só no diálogo.
    const modalContainer =
      dialog.parentElement instanceof HTMLElement
        ? dialog.parentElement
        : dialog;
    const unregisterModalContainer = registerModalContainer(modalContainer);
    const previous =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;

    const focusFirst = () => {
      const explicit =
        dialog.querySelector<HTMLElement>("[data-autofocus]");
      const control = dialog.querySelector<HTMLElement>(
        'input:not([type="hidden"]):not([disabled]), select:not([disabled]), textarea:not([disabled])',
      );
      const focusables = Array.from(
        dialog.querySelectorAll<HTMLElement>(FOCUSABLE),
      );
      const target = explicit || control || focusables[0] || dialog;
      target.focus({ preventScroll: true });
    };
    const timer = window.setTimeout(focusFirst, 0);

    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        closeRef.current();
        return;
      }
      if (event.key !== "Tab") return;
      // Inclui controles portalizados no mesmo fundo (Snackbar global),
      // para Tab/Shift+Tab alcançá-los sem furar a contenção. Sem nenhum
      // portal extra, o conjunto é exatamente o do diálogo (como antes).
      const focusables = Array.from(
        modalContainer.querySelectorAll<HTMLElement>(FOCUSABLE),
      );
      if (!focusables.length) {
        event.preventDefault();
        dialog.focus();
        return;
      }
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      if (event.shiftKey && (document.activeElement === first || document.activeElement === dialog)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };

    document.addEventListener("keydown", handleKey, true);
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("keydown", handleKey, true);
      document.body.style.overflow = previousOverflow;
      unregisterModalContainer();
      previous?.focus?.({ preventScroll: true });
    };
  }, []);

  return createPortal(
    <div
      className="modal-bg"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) closeRef.current();
      }}
    >
      <div
        ref={dialogRef}
        className={cx("modal", `modal--${size}`, className)}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
      >
        <div className="modal-head">
          <h2 id={titleId}>{title}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label="Fechar"
            title="Fechar"
            onClick={() => closeRef.current()}
          >
            <X size={18} aria-hidden="true" />
          </button>
        </div>
        {children}
      </div>
    </div>,
    document.body,
  );
}

export type ConfirmOptions = {
  title: string;
  message?: React.ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: "primary" | "danger";
};

type ConfirmState = ConfirmOptions & { resolve: (value: boolean) => void };

/**
 * Diálogo de confirmação acessível no lugar de window.confirm().
 * Uso: const { confirm, confirmDialog } = useConfirm(); ... {confirmDialog}
 */
export function useConfirm() {
  const [request, setRequest] = useState<ConfirmState | null>(null);

  const confirm = useCallback(
    (options: ConfirmOptions) =>
      new Promise<boolean>((resolve) => {
        setRequest({ ...options, resolve });
      }),
    [],
  );

  const settle = (value: boolean) => {
    setRequest((current) => {
      current?.resolve(value);
      return null;
    });
  };

  const confirmDialog = request ? (
    <Modal title={request.title} onClose={() => settle(false)} size="sm">
      {request.message != null && (
        <div className="confirm-body">{request.message}</div>
      )}
      <div className="modal-actions">
        <button
          type="button"
          className="button secondary"
          data-autofocus
          onClick={() => settle(false)}
        >
          {request.cancelLabel || "Cancelar"}
        </button>
        <button
          type="button"
          className={cx(
            "button",
            request.tone === "danger" && "button--danger",
          )}
          onClick={() => settle(true)}
        >
          {request.confirmLabel || "Confirmar"}
        </button>
      </div>
    </Modal>
  ) : null;

  return { confirm, confirmDialog };
}

export function ProgressBar({
  value,
  max = 100,
  label,
  tone = "positive",
  className,
}: {
  value: number;
  max?: number;
  label?: string;
  tone?: "positive" | "warning" | "negative" | "neutral";
  className?: string;
}) {
  const safeMax = max > 0 ? max : 1;
  const percent = Math.max(0, Math.min(100, (value / safeMax) * 100));
  return (
    <div
      className={cx("progress", `progress--${tone}`, className)}
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={Math.round(safeMax)}
      aria-valuenow={Math.round(Math.max(0, Math.min(max, value)))}
    >
      <span style={{ transform: `scaleX(${percent / 100})` }} />
    </div>
  );
}

export function TableWrap({
  children,
  className,
}: {
  children: React.ReactNode;
  className?: string;
}) {
  return <div className={cx("table-wrap", className)}>{children}</div>;
}

export function EmptyState({
  icon,
  title,
  children,
  className,
}: {
  icon?: React.ReactNode;
  title: React.ReactNode;
  children?: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cx("empty", className)}>
      {icon && <div className="empty-icon">{icon}</div>}
      <strong>{title}</strong>
      {children && <span>{children}</span>}
    </div>
  );
}

export function Badge({
  tone = "neutral",
  children,
  className,
}: {
  tone?: "positive" | "negative" | "warning" | "neutral" | "info" | "lime";
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <span className={cx("badge", `badge--${tone}`, className)}>{children}</span>
  );
}
