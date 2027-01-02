import { ReactNode } from "react";

// Simgeler süslemedir; adı her zaman düğme taşır.
const icon = (shape: ReactNode) => () => (
  <svg
    className="icon"
    width="20"
    height="20"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    {shape}
  </svg>
);

export const SearchIcon = icon(<path d="M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13ZM15.5 15.5 20 20" />);
export const CloseIcon = icon(<path d="M6 6l12 12M18 6 6 18" />);
export const CheckIcon = icon(<path d="m5 12.5 4.5 4.5L19 7.5" />);
export const BackIcon = icon(<path d="M14.5 5.5 8 12l6.5 6.5" />);
// Ayar sürgüleri
export const SettingsIcon = icon(
  <>
    <path d="M4 7h9M19 7h1M4 17h1M11 17h9" />
    <circle cx="16" cy="7" r="2.6" />
    <circle cx="8" cy="17" r="2.6" />
  </>,
);

// Uygulama logosu (docs/design/logo.svg)
export const Logo = ({ size = 40 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 48 48" aria-hidden="true">
    <path d="M10 4H30L40 14V41a3 3 0 0 1-3 3H10a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Z" fill="#1B6EC2" />
    <path d="M30 4 40 14H33a3 3 0 0 1-3-3Z" fill="#9CCBF5" />
    <rect x="3" y="22" width="34" height="10" rx="2" fill="#FFCA28" />
    <path d="M13 38h18M13 16h10" stroke="#FFF" strokeWidth="3" strokeLinecap="round" />
  </svg>
);
