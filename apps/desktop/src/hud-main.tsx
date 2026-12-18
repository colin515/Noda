import React from "react";
import ReactDOM from "react-dom/client";
import { FloatingMiniHud } from "./components/FloatingMiniHud";
import "./index.css";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <FloatingMiniHud standalone />
  </React.StrictMode>,
);
