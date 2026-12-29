type IconProps = { size?: number };

const base = (size: number) => ({
  width: size,
  height: size,
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.8,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
});

export const IconAdapter = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <rect x="3" y="9" width="18" height="11" rx="2" />
    <path d="M7 9V6a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v3" />
    <path d="M7 13h.01M11 13h.01M15 13h.01" />
  </svg>
);

export const IconSubnet = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <rect x="9" y="3" width="6" height="5" rx="1" />
    <rect x="2" y="16" width="6" height="5" rx="1" />
    <rect x="16" y="16" width="6" height="5" rx="1" />
    <path d="M12 8v4M12 12H5v4M12 12h7v4" />
  </svg>
);

/** DHCP: een kastje dat adressen "uitzendt". */
export const IconDhcp = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <rect x="3" y="14" width="18" height="7" rx="2" />
    <path d="M7 17.5h.01M11 17.5h.01" />
    <path d="M12 14v-3" />
    <path d="M8.5 7.5a5 5 0 0 1 7 0" />
    <path d="M5.5 4.5a9.5 9.5 0 0 1 13 0" />
  </svg>
);

export const IconPing = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <path d="M2 12h4l3 8 4-16 3 8h6" />
  </svg>
);

/** Instellingen: tandwiel. */
export const IconSettings = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <circle cx="12" cy="12" r="3" />
    <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3h0a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8v0a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />
  </svg>
);

export const IconWifi = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <path d="M2 8.5a16 16 0 0 1 20 0" />
    <path d="M5 12a11 11 0 0 1 14 0" />
    <path d="M8.5 15.5a6 6 0 0 1 7 0" />
    <path d="M12 19h.01" />
  </svg>
);

export const IconAbout = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <circle cx="12" cy="12" r="9" />
    <path d="M12 11v5M12 8h.01" />
  </svg>
);

export const IconCopy = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <rect x="9" y="9" width="11" height="11" rx="2" />
    <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
  </svg>
);

export const IconGlobe = ({ size = 18 }: IconProps) => (
  <svg {...base(size)}>
    <circle cx="12" cy="12" r="9" />
    <path d="M3 12h18M12 3c2.5 2.5 4 5.7 4 9s-1.5 6.5-4 9c-2.5-2.5-4-5.7-4-9s1.5-6.5 4-9z" />
  </svg>
);

/** Kleine pijltjes op een vlak van 12 bij 12. */
const arrow = (size: number, strokeWidth: number) => ({
  viewBox: "0 0 12 12",
  width: size,
  height: size,
  fill: "none",
  stroke: "currentColor",
  strokeWidth,
});

export const IconChevron = ({ size = 10 }: IconProps) => (
  <svg {...arrow(size, 1.5)}>
    <path d="M3 4.5 L6 7.5 L9 4.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

export const IconArrowUp = ({ size = 10 }: IconProps) => (
  <svg {...arrow(size, 1.6)}>
    <path d="M6 9.5 V2.5 M3 5.5 L6 2.5 L9 5.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

export const IconArrowDown = ({ size = 10 }: IconProps) => (
  <svg {...arrow(size, 1.6)}>
    <path d="M6 2.5 V9.5 M3 6.5 L6 9.5 L9 6.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);
