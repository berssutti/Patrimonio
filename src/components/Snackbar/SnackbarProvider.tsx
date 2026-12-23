import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";
import { cx } from "../../ui";
import {
  SNACKBAR_DEFAULT_DURATIONS,
  SNACKBAR_EXIT_MS,
  SNACKBAR_RESURFACE_MS,
  Snackbar,
  type SnackbarAction,
  type SnackbarVariant,
} from "./Snackbar";
import {
  SnackbarContext,
  type SnackbarApi,
  type SnackbarClearOptions,
  type SnackbarOptions,
  type SnackbarPriority,
} from "./SnackbarContext";
import {
  getActiveModalContainer,
  subscribeModalContainers,
} from "./modalRegistry";

type Entry = {
  id: string;
  key?: string;
  message: string;
  variant: SnackbarVariant;
  /** Duração definitiva; `null` = persistente. */
  duration: number | null;
  /** Duração efetiva enquanto visível (persistente reexibida ganha janela). */
  effectiveDuration: number | null;
  /** true quando uma persistente reapareceu havendo fila atrás dela. */
  resurfaced: boolean;
  version: number;
  priority: SnackbarPriority;
  action?: SnackbarAction;
  dismissible: boolean;
};

type State = {
  current: Entry | null;
  queue: Entry[];
  exiting: boolean;
  /** Ao sair, a atual volta para a fila (rotação) em vez de ser descartada. */
  yieldOnRemove: boolean;
};

const EMPTY: State = {
  current: null,
  queue: [],
  exiting: false,
  yieldOnRemove: false,
};

function asQueued(entry: Entry): Entry {
  return { ...entry, effectiveDuration: null, resurfaced: false };
}

function asCurrent(entry: Entry): Entry {
  return {
    ...entry,
    effectiveDuration: entry.duration,
    resurfaced: false,
  };
}

/** Insere respeitando prioridade: high antes de normal, FIFO por nível. */
function insertQueued(queue: Entry[], entry: Entry): Entry[] {
  const queued = asQueued(entry);
  if (queued.priority === "high") {
    const firstNormal = queue.findIndex((item) => item.priority === "normal");
    if (firstNormal >= 0) {
      const next = [...queue];
      next.splice(firstNormal, 0, queued);
      return next;
    }
  }
  return [...queue, queued];
}

function promote(queue: Entry[]): { current: Entry | null; queue: Entry[] } {
  if (!queue.length) return { current: null, queue: [] };
  const [first, ...rest] = queue;
  const resurfaced = first.duration === null && rest.length > 0;
  return {
    current: {
      ...first,
      resurfaced,
      effectiveDuration: resurfaced ? SNACKBAR_RESURFACE_MS : first.duration,
    },
    queue: rest,
  };
}

function enqueue(
  state: State,
  entry: Entry,
): { state: State; id: string } {
  // 1) Mesma `key` substitui onde estiver (visível inclusive em saída, ou
  //    na fila), preservando o id já entregue ao chamador.
  if (entry.key !== undefined) {
    if (state.current && state.current.key === entry.key) {
      const replaced: Entry = {
        ...entry,
        id: state.current.id,
        version: state.current.version + 1,
      };
      return {
        state: {
          current: asCurrent(replaced),
          queue: state.queue,
          exiting: false,
          yieldOnRemove: false,
        },
        id: state.current.id,
      };
    }
    const queuedIndex = state.queue.findIndex(
      (item) => item.key === entry.key,
    );
    if (queuedIndex >= 0) {
      const existing = state.queue[queuedIndex];
      const replaced: Entry = {
        ...entry,
        id: existing.id,
        version: existing.version + 1,
      };
      const without = state.queue.filter((_, index) => index !== queuedIndex);
      return {
        state: { ...state, queue: insertQueued(without, replaced) },
        id: existing.id,
      };
    }
  } else {
    // 2) Sem key: deduplicar por variante+mensagem (visível ou na fila).
    if (
      state.current &&
      !state.exiting &&
      state.current.variant === entry.variant &&
      state.current.message === entry.message
    ) {
      return { state, id: state.current.id };
    }
    const duplicate = state.queue.find(
      (item) =>
        item.variant === entry.variant && item.message === entry.message,
    );
    if (duplicate) return { state, id: duplicate.id };
  }

  // 3) Sem nada visível: assume imediatamente.
  if (!state.current) {
    return {
      state: {
        current: asCurrent(entry),
        queue: state.queue,
        exiting: false,
        yieldOnRemove: false,
      },
      id: entry.id,
    };
  }

  // 4) Há saída em andamento: entra na fila e será promovida a seguir.
  if (state.exiting) {
    return {
      state: { ...state, queue: insertQueued(state.queue, entry) },
      id: entry.id,
    };
  }

  // 5) Persistente visível nunca trava: é rebaixada para pendente (atrás
  //    das ainda não exibidas da mesma prioridade) e a nova assume já.
  if (state.current.duration === null) {
    return {
      state: {
        current: asCurrent(entry),
        queue: insertQueued(state.queue, state.current),
        exiting: false,
        yieldOnRemove: false,
      },
      id: entry.id,
    };
  }

  // 6) Caso comum: fila por prioridade.
  return {
    state: { ...state, queue: insertQueued(state.queue, entry) },
    id: entry.id,
  };
}

function removeCurrent(state: State): State {
  if (!state.current || !state.exiting) return state;
  if (state.yieldOnRemove) {
    // Rotação: a persistente que apenas reapareceu volta ao fim da fila,
    // para as ainda não exibidas avançarem antes de ela reaparecer.
    const queue = [...state.queue, asQueued(state.current)];
    const promoted = promote(queue);
    return { ...promoted, exiting: false, yieldOnRemove: false };
  }
  const promoted = promote(state.queue);
  return { ...promoted, exiting: false, yieldOnRemove: false };
}

function normalizeDuration(
  variant: SnackbarVariant,
  duration: number | null | undefined,
): number | null {
  if (duration === undefined) return SNACKBAR_DEFAULT_DURATIONS[variant];
  if (duration === null || !Number.isFinite(duration) || duration <= 0) {
    return null;
  }
  return duration;
}

function resolvePriority(
  variant: SnackbarVariant,
  priority: SnackbarPriority | undefined,
): SnackbarPriority {
  if (priority) return priority;
  return variant === "error" ? "high" : "normal";
}

function prefersReducedMotion(): boolean {
  try {
    if (
      typeof document !== "undefined" &&
      document.documentElement?.dataset.motion === "reduced"
    ) {
      return true;
    }
    return (
      typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    );
  } catch {
    return false;
  }
}

function getServerActiveModalContainer(): HTMLElement | null {
  return null;
}

/**
 * Uma notificação global visível por vez.
 *
 * Fila/prioridade: high antes de normal (FIFO por nível); erro persistente
 * visível é rebaixado para pendente quando qualquer nova notificação chega
 * (e a nova assume), e persistentes que reaparecem com fila atrás ganham
 * apenas `SNACKBAR_RESURFACE_MS` antes de rotacionar de volta — portanto
 * nunca bloqueiam feedbacks posteriores. Pendentes aparecem no indicador
 * "+N pendentes" da viewport. Nada é persistido entre sessões.
 *
 * Pausa do temporizador por fontes independentes (ponteiro, foco,
 * documento oculto, janela sem foco): basta uma ativa para pausar; o
 * tempo restante é retomado quando todas liberam.
 */
export function SnackbarProvider({ children }: { children: React.ReactNode }) {
  const [state, setState] = useState<State>(EMPTY);
  // Espelho síncrono: `show` precisa devolver id coerente de imediato
  // (deduplicação/substituição por key) sem esperar o render.
  const stateRef = useRef<State>(EMPTY);
  const idRef = useRef(0);
  const sessionRef = useRef(0);
  const remainingRef = useRef<number | null>(null);
  const viewportRef = useRef<HTMLDivElement | null>(null);

  const [pointerPaused, setPointerPaused] = useState(false);
  const [focusPaused, setFocusPaused] = useState(false);
  const [documentPaused, setDocumentPaused] = useState(
    () => typeof document !== "undefined" && document.hidden,
  );
  const [windowPaused, setWindowPaused] = useState(false);
  const paused = pointerPaused || focusPaused || documentPaused || windowPaused;

  const [raised, setRaised] = useState(false);

  const modalContainer = useSyncExternalStore(
    subscribeModalContainers,
    getActiveModalContainer,
    getServerActiveModalContainer,
  );

  const commit = useCallback((next: State) => {
    stateRef.current = next;
    setState(next);
  }, []);

  const update = useCallback(
    (fn: (current: State) => State) => {
      const next = fn(stateRef.current);
      if (next !== stateRef.current) commit(next);
      return next;
    },
    [commit],
  );

  const current = state.current;
  const currentId = current?.id ?? null;
  const currentVersion = current?.version ?? 0;

  // Nova entrada (ou substituição) recomeça com a duração cheia e sem
  // pausa de ponteiro/foco herdada: o elemento anterior sumiu (o foco nele
  // se perde e um leave pode nunca chegar). Ponteiro parado sobre a nova
  // notificação dispara um novo pointerenter no navegador real.
  useEffect(() => {
    remainingRef.current = current ? current.effectiveDuration : null;
    setPointerPaused(false);
    setFocusPaused(false);
    if (!current) {
      setRaised(false);
      return;
    }
    const computeRaised = () => {
      const el = document.activeElement;
      if (!(el instanceof HTMLElement) || el === document.body) {
        setRaised(false);
        return;
      }
      if (viewportRef.current?.contains(el)) {
        setRaised(false);
        return;
      }
      try {
        const rect = el.getBoundingClientRect();
        setRaised(
          rect.height > 0 && rect.bottom > window.innerHeight - 80,
        );
      } catch {
        setRaised(false);
      }
    };
    computeRaised();
    document.addEventListener("focusin", computeRaised);
    return () => document.removeEventListener("focusin", computeRaised);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentId, currentVersion]);

  // Fontes globais de pausa: documento oculto e janela sem foco.
  useEffect(() => {
    const onVisibility = () => setDocumentPaused(document.hidden);
    const onBlur = () => setWindowPaused(true);
    const onFocus = () => setWindowPaused(document.hidden);
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("blur", onBlur);
    window.addEventListener("focus", onFocus);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("focus", onFocus);
    };
  }, []);

  // Temporizador com retomada do tempo restante por fonte de pausa.
  useEffect(() => {
    if (!current || state.exiting || paused) return;
    if (current.effectiveDuration == null) return;

    const duration = remainingRef.current ?? current.effectiveDuration;
    if (duration <= 0) {
      remainingRef.current = 0;
      if (current.resurfaced) {
        update((s) =>
          s.current?.id === current.id
            ? { ...s, exiting: true, yieldOnRemove: true }
            : s,
        );
      } else {
        update((s) =>
          s.current?.id === current.id && !s.exiting
            ? { ...s, exiting: true, yieldOnRemove: false }
            : s,
        );
      }
      return;
    }

    const startedAt = Date.now();
    const timer = window.setTimeout(() => {
      remainingRef.current = 0;
      const timedOutResurfaced = current.resurfaced;
      update((s) => {
        if (s.current?.id !== current.id || s.exiting) return s;
        return timedOutResurfaced
          ? { ...s, exiting: true, yieldOnRemove: true }
          : { ...s, exiting: true, yieldOnRemove: false };
      });
    }, duration);

    return () => {
      window.clearTimeout(timer);
      const elapsed = Date.now() - startedAt;
      remainingRef.current = Math.max(0, duration - elapsed);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentId, currentVersion, current?.effectiveDuration, current?.resurfaced, state.exiting, paused]);

  // Saída antes de promover a próxima; movimento reduzido remove já.
  useEffect(() => {
    if (!current || !state.exiting) return;
    const delay = prefersReducedMotion() ? 0 : SNACKBAR_EXIT_MS;
    const timer = window.setTimeout(() => {
      update((s) => removeCurrent(s));
    }, delay);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentId, currentVersion, state.exiting]);

  const show = useCallback(
    (message: string, options: SnackbarOptions = {}) => {
      const text = message.trim();
      if (!text) return "";
      const variant = options.variant ?? "info";
      const entry: Entry = {
        id: `snackbar-${++idRef.current}`,
        key: options.key,
        message: text,
        variant,
        duration: normalizeDuration(variant, options.duration),
        effectiveDuration: null,
        resurfaced: false,
        version: 0,
        priority: resolvePriority(variant, options.priority),
        action: options.action,
        dismissible: options.dismissible ?? true,
      };
      const result = enqueue(stateRef.current, entry);
      if (result.state !== stateRef.current) commit(result.state);
      return result.id;
    },
    [commit],
  );

  const success = useCallback(
    (message: string, options?: SnackbarOptions) =>
      show(message, { ...options, variant: "success" }),
    [show],
  );
  const error = useCallback(
    (message: string, options?: SnackbarOptions) =>
      show(message, { ...options, variant: "error" }),
    [show],
  );
  const warning = useCallback(
    (message: string, options?: SnackbarOptions) =>
      show(message, { ...options, variant: "warning" }),
    [show],
  );
  const info = useCallback(
    (message: string, options?: SnackbarOptions) =>
      show(message, { ...options, variant: "info" }),
    [show],
  );

  const dismiss = useCallback(
    (id?: string) => {
      update((s) => {
        if (id == null) {
          if (!s.current) return s.queue.length ? EMPTY : s;
          return { ...s, queue: [], exiting: true, yieldOnRemove: false };
        }
        if (s.queue.some((entry) => entry.id === id)) {
          return {
            ...s,
            queue: s.queue.filter((entry) => entry.id !== id),
          };
        }
        if (s.current?.id === id && !s.exiting) {
          return { ...s, exiting: true, yieldOnRemove: false };
        }
        return s;
      });
    },
    [update],
  );

  const resetPauses = useCallback(() => {
    setPointerPaused(false);
    setFocusPaused(false);
  }, []);

  const clear = useCallback(
    (options?: SnackbarClearOptions) => {
      if (options?.immediate) {
        if (stateRef.current !== EMPTY) commit(EMPTY);
        remainingRef.current = null;
        resetPauses();
        return;
      }
      dismiss();
    },
    [commit, dismiss, resetPauses],
  );

  const getSessionToken = useCallback(() => sessionRef.current, []);
  const isSessionCurrent = useCallback(
    (token: number) => token === sessionRef.current,
    [],
  );
  const invalidateSession = useCallback(() => {
    sessionRef.current += 1;
    commit(EMPTY);
    remainingRef.current = null;
    resetPauses();
    return sessionRef.current;
  }, [commit, resetPauses]);

  const api = useMemo<SnackbarApi>(
    () => ({
      show,
      success,
      error,
      warning,
      info,
      dismiss,
      clear,
      getSessionToken,
      isSessionCurrent,
      invalidateSession,
    }),
    [
      show,
      success,
      error,
      warning,
      info,
      dismiss,
      clear,
      getSessionToken,
      isSessionCurrent,
      invalidateSession,
    ],
  );

  const handleFocusOut = useCallback(
    (event: React.FocusEvent<HTMLDivElement>) => {
      if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
        setFocusPaused(false);
      }
    },
    [],
  );

  const pendingCount =
    state.queue.length + (state.yieldOnRemove && state.exiting ? 1 : 0);

  const portalTarget =
    modalContainer && modalContainer.isConnected
      ? modalContainer
      : typeof document !== "undefined"
        ? document.body
        : null;

  const globalSnackbar =
    current && portalTarget
      ? createPortal(
          <div
            ref={viewportRef}
            className={cx(
              "snackbar-viewport",
              raised && "snackbar-viewport--raised",
              modalContainer && "snackbar-viewport--in-modal",
            )}
            data-pending-count={pendingCount > 0 ? pendingCount : undefined}
            data-raised={raised ? "true" : undefined}
          >
            <Snackbar
              mode="global"
              variant={current.variant}
              message={current.message}
              action={
                current.action
                  ? {
                      label: current.action.label,
                      onClick: () => {
                        current.action?.onClick();
                        update((s) =>
                          s.current?.id === current.id && !s.exiting
                            ? { ...s, exiting: true, yieldOnRemove: false }
                            : s,
                        );
                      },
                    }
                  : undefined
              }
              leaving={state.exiting}
              onDismiss={
                current.dismissible
                  ? () =>
                      update((s) =>
                        s.current?.id === current.id && !s.exiting
                          ? { ...s, exiting: true, yieldOnRemove: false }
                          : s,
                      )
                  : undefined
              }
              onPointerEnter={() => setPointerPaused(true)}
              onPointerLeave={() => setPointerPaused(false)}
              onFocus={() => setFocusPaused(true)}
              onBlur={handleFocusOut}
            />
            {pendingCount > 0 && (
              <span className="snackbar-pending">
                +{pendingCount}{" "}
                {pendingCount === 1 ? "pendente" : "pendentes"}
              </span>
            )}
          </div>,
          portalTarget,
        )
      : null;

  return (
    <SnackbarContext.Provider value={api}>
      {children}
      {globalSnackbar}
    </SnackbarContext.Provider>
  );
}
