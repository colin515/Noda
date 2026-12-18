import React from "react";

interface BrandMarkProps {
  size?: number;
  className?: string;
}

/** Original minimal geometric Noda logo mark (concentric node + orbit dot). */
export const BrandMark: React.FC<BrandMarkProps> = ({ size = 24, className = "" }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 32 32"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    className={className}
    aria-label="Noda logo"
  >
    <rect x="2" y="2" width="28" height="28" rx="8" className="fill-[#10a37f]/15 stroke-[#10a37f]" strokeWidth="1.75" />
    <circle cx="16" cy="16" r="5.5" className="fill-[#10a37f]" />
    <circle cx="22.5" cy="9.5" r="2.25" className="fill-current opacity-90" />
  </svg>
);
