/**
 * Registro dos contêineres dos modais abertos (portal body > .modal-bg).
 *
 * O SnackbarProvider portaliza a notificação global para o `.modal-bg` do
 * modal mais recente, de modo que seus botões participem da contenção de
 * foco do Modal e continuem alcançáveis por teclado sem roubar foco.
 * Arquivo intencionalmente sem imports de React/ui para evitar ciclos:
 * `src/ui.tsx` (Modal) registra; o provider assina.
 */

type Listener = () => void;

const stack: HTMLElement[] = [];
const listeners = new Set<Listener>();

function notify() {
  listeners.forEach((listener) => listener());
}

export function registerModalContainer(container: HTMLElement): () => void {
  if (!stack.includes(container)) stack.push(container);
  notify();
  return () => unregisterModalContainer(container);
}

export function unregisterModalContainer(container: HTMLElement) {
  let changed = false;
  for (let index = stack.length - 1; index >= 0; index -= 1) {
    if (stack[index] === container) {
      stack.splice(index, 1);
      changed = true;
    }
  }
  if (changed) notify();
}

export function getActiveModalContainer(): HTMLElement | null {
  for (let index = stack.length - 1; index >= 0; index -= 1) {
    const container = stack[index];
    if (container.isConnected) return container;
  }
  return null;
}

export function subscribeModalContainers(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
