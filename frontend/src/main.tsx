import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/components.css";
import "./styles/shell.css";
import "./styles/dashboard.css";
import "./styles/settings.css";
import "./styles/cleanup.css";
import "./styles/browsers.css";
import "./styles/apps.css";
import "./styles/analyzer.css";
import "./styles/startup.css";
import "./styles/reports.css";

const container = document.getElementById("root");
if (!container) {
  throw new Error("Root element is missing");
}

createRoot(container).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
