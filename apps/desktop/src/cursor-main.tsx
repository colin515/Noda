import React from "react";
import ReactDOM from "react-dom/client";
import { VirtualCursorOverlay } from "./components/VirtualCursorOverlay";
import "./index.css";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <VirtualCursorOverlay standalone />
  </React.StrictMode>,
);
