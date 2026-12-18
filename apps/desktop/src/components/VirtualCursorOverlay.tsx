import React, { useEffect, useState } from "react";
import type { CursorOverlayState } from "@noda/shared-types";
import { nodaBridge } from "../lib/nodaBridge";

interface VirtualCursorOverlayProps {
  /** When rendered inside the standalone Tauri `virtual-cursor` window, listens to Tauri events directly */
  standalone?: boolean;
  state?: CursorOverlayState;
}

const IDLE_STATE: CursorOverlayState = {
  visible: false,
  controlling: false,
  status: "idle",
  x: 480,
  y: 280,
  clicking: false,
  action_label: "Noda Agent",
  ignore_user_mouse: true,
  pause_hotkey: "Escape",
};

/**
 * Full-screen luminous green border shade (ChatGPT-style computer control indicator)
 * + dedicated gliding virtual agent pointer with click ripple & live action label.
 * Always strictly click-through (`pointer-events-none`) so it never blocks the screen.
 */
export const VirtualCursorOverlay: React.FC<VirtualCursorOverlayProps> = ({
  standalone = false,
  state: propState,
}) => {
  const [liveState, setLiveState] = useState<CursorOverlayState>(propState ?? IDLE_STATE);

  useEffect(() => {
    if (!standalone) return;
    let unsub: (() => void) | undefined;
    void nodaBridge
      .subscribeCursorUpdate((next) => setLiveState(next))
      .then((fn) => {
        unsub = fn;
      });
    return () => {
      unsub?.();
    };
  }, [standalone]);

  const current = standalone ? liveState : propState ?? IDLE_STATE;
  if (!current.controlling && !current.visible) {
    return null;
  }

  const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
  const cssX = Math.max(0, Math.round(current.x / dpr));
  const cssY = Math.max(0, Math.round(current.y / dpr));

  const glowClass =
    current.status === "paused"
      ? "noda-border-glow-paused"
      : current.status === "waiting_user"
        ? "noda-border-glow-waiting"
        : "noda-border-glow-running";

  const dotColor =
    current.status === "paused"
      ? "bg-amber-400"
      : current.status === "waiting_user"
        ? "bg-sky-400"
        : "bg-emerald-400 animate-pulse";

  const pillText =
    current.status === "paused"
      ? `Noda Paused · Press ${current.pause_hotkey} to resume`
      : current.status === "waiting_user"
        ? "Noda has a question for you"
        : `Noda is controlling your PC · Press ${current.pause_hotkey} to pause`;

  return (
    <div className="pointer-events-none fixed inset-0 z-50 overflow-hidden">
      {/* ChatGPT-style luminous border shade around entire screen */}
      {current.controlling && (
        <>
          <div className={`pointer-events-none fixed inset-0 ${glowClass}`} />
          <div className="pointer-events-none fixed top-3 left-1/2 -translate-x-1/2 flex items-center gap-2 px-3.5 py-1.5 rounded-full bg-[#101413]/85 border border-emerald-400/40 backdrop-blur-md shadow-xl text-[11px] font-medium text-white">
            <span className={`w-2 h-2 rounded-full ${dotColor}`} />
            <span>{pillText}</span>
            {current.ignore_user_mouse && current.status === "running" && (
              <span className="ml-1 px-1.5 py-0.5 rounded-full bg-emerald-500/20 text-emerald-200 text-[10px]">
                Mouse locked to agent
              </span>
            )}
          </div>
        </>
      )}

      {/* Dedicated glowing virtual agent mouse pointer */}
      {current.visible && (
        <div
          className="pointer-events-none fixed top-0 left-0 will-change-transform"
          style={{
            transform: `translate(${cssX}px, ${cssY}px)`,
            transition: "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)",
          }}
        >
          {/* Click ripple ring */}
          {current.clicking && (
            <div className="absolute -top-4 -left-4 w-8 h-8 rounded-full border-2 border-emerald-300 bg-emerald-400/25 noda-click-ripple" />
          )}

          {/* Custom Noda pointer arrow */}
          <svg
            width="28"
            height="28"
            viewBox="0 0 28 28"
            fill="none"
            className="drop-shadow-[0_2px_10px_rgba(16,185,129,0.85)]"
          >
            <path
              d="M4 3L22 13L13.5 15.5L10.5 24L4 3Z"
              fill={current.status === "paused" ? "#f59e0b" : current.status === "waiting_user" ? "#0ea5e9" : "#10b981"}
              stroke="#ffffff"
              strokeWidth="2"
              strokeLinejoin="round"
            />
          </svg>

          {/* Action pill next to pointer */}
          {current.action_label && (
            <div className="ml-5 -mt-1.5 px-2.5 py-0.5 rounded-full bg-[#0f1715]/90 border border-emerald-400/50 text-emerald-100 text-[11px] font-semibold shadow-xl whitespace-nowrap">
              {current.action_label}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
