import { useContext } from "react";
import { SnackbarContext, type SnackbarApi } from "./SnackbarContext";

/** Acesso às notificações globais do APP. */
export function useSnackbar(): SnackbarApi {
  const context = useContext(SnackbarContext);
  if (!context) {
    throw new Error("useSnackbar precisa estar dentro de <SnackbarProvider>.");
  }
  return context;
}
