import "./style.css";
import { createRoot } from "react-dom/client";
import App from "./App";
import { SelectMenus } from "./SelectMenus";

try {
  const savedTheme = localStorage.getItem("theme");
  if (savedTheme === "dark") {
    document.documentElement.dataset.theme = "dark";
    document.documentElement.style.colorScheme = "dark";
  }
  if (localStorage.getItem("motion") === "reduced") {
    document.documentElement.dataset.motion = "reduced";
  }
} catch {
  /* Preferências locais indisponíveis: segue com os padrões. */
}

createRoot(document.getElementById("root")!).render(
  <>
    <SelectMenus />
    <App />
  </>,
);
