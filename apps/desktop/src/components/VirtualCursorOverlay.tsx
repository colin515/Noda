import React from "react";

interface VirtualCursorOverlayProps {
  x?: number;
  y?: number;
  label?: string;
}

/** Distinct glowing Noda virtual agent pointer shown during visual UI actions without stealing user's mouse. */
export const VirtualCursorOverlay: React.FC<VirtualCursorOverlayProps> = ({
  x = 48,
  y = 48,
  label = "Noda Agent",
}) => (
  <div
    className="pointer-events-none fixed z-50 transition-transform duration-150"
    style={{ transform: `translate(${x}px, ${y}px)` }}
  >
    <svg width="24" height="24" viewBox="0 0 24 24" fill="none">
      <path
        d="M4 3L19 11.5L12 13.5L9.5 20.5L4 3Z"
        fill="#10a37f"
        stroke="#ffffff"
        strokeWidth="1.5"
        strokeLinejoin="round"
      />
    </svg>
    <div className="ml-4 -mt-1 px-2 py-0.5 rounded-full bg-[#10a37f] text-white text-[10px] font-semibold shadow-lg whitespace-nowrap">
      {label}
    </div>
  </div>
);
