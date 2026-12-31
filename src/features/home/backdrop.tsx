/** What is behind the Home: soft light and simple shapes, drawn here (docs/UI_SPEC.md §10.1). */
import { useId, type CSSProperties } from "react";

import type { Backdrop as BackdropId } from "@/lib/bindings";
import { cn } from "@/lib/utils";

import type { Moment } from "./greeting";

type Theme = "light" | "dark";

const PAPER: Record<Theme, string> = {
  light: "oklch(0.985 0.004 265)",
  dark: "oklch(0.165 0.008 265)",
};

const glow = (size: string, at: string, color: string, strength: number, end = 72) =>
  `radial-gradient(${size} at ${at}, color-mix(in oklch, ${color} ${Math.min(100, strength)}%, transparent), transparent ${end}%)`;

/** The two lights of the sky, which change with the hour. */
const SKY: Record<Moment, [string, string]> = {
  morning: ["oklch(0.83 0.13 70)", "oklch(0.8 0.11 230)"],
  afternoon: ["oklch(0.8 0.12 220)", "oklch(0.86 0.12 95)"],
  evening: ["oklch(0.76 0.15 40)", "oklch(0.7 0.16 320)"],
  night: ["oklch(0.66 0.16 285)", "oklch(0.72 0.12 245)"],
};

function light(id: BackdropId, theme: Theme, moment: Moment): string[] {
  const dark = theme === "dark";
  const k = dark ? 0.52 : 1;
  switch (id) {
    case "sky": {
      const [a, b] = SKY[moment];
      return [
        glow("95% 80%", "10% -10%", a, 88 * k, 74),
        glow("95% 90%", "94% 0%", b, 88 * k, 76),
        glow("90% 60%", "50% 118%", b, 40 * k),
      ];
    }
    case "dawn":
      return [
        glow("70% 62%", "50% 110%", "oklch(0.83 0.16 62)", 98 * k),
        glow("125% 82%", "50% 116%", "oklch(0.76 0.15 12)", 88 * k),
        glow("95% 70%", "85% -15%", "oklch(0.8 0.1 290)", 72 * k),
      ];
    case "sunset":
      return [
        glow("55% 48%", "50% 104%", "oklch(0.86 0.17 78)", 100 * k),
        glow("120% 78%", "50% 108%", "oklch(0.72 0.19 35)", 92 * k, 76),
        glow("110% 90%", "15% -10%", "oklch(0.62 0.17 300)", 70 * k, 78),
        glow("100% 80%", "95% -5%", "oklch(0.68 0.18 350)", 62 * k, 76),
      ];
    case "aurora":
      return [
        glow("48% 95%", "20% 0%", "oklch(0.82 0.19 160)", 78 * k, 76),
        glow("38% 85%", "50% -8%", "oklch(0.8 0.15 190)", 70 * k, 76),
        glow("52% 95%", "84% 2%", "oklch(0.66 0.2 300)", 72 * k, 76),
        glow("120% 50%", "50% 112%", "oklch(0.72 0.1 220)", 45 * k),
      ];
    case "nebula":
      return [
        glow("62% 66%", "24% 28%", "oklch(0.66 0.23 325)", 72 * k, 76),
        glow("66% 72%", "78% 24%", "oklch(0.62 0.2 275)", 78 * k, 76),
        glow("70% 62%", "58% 92%", "oklch(0.74 0.15 230)", 66 * k, 76),
        glow("40% 40%", "6% 92%", "oklch(0.76 0.16 25)", 46 * k),
      ];
    case "ocean":
      return [
        glow("110% 72%", "50% -14%", "oklch(0.88 0.08 210)", 90 * k),
        glow("120% 80%", "50% 116%", "oklch(0.6 0.16 245)", 74 * k, 78),
        glow("50% 60%", "96% 46%", "oklch(0.78 0.13 190)", 58 * k),
      ];
    case "forest":
      return [
        glow("85% 75%", "18% -8%", "oklch(0.88 0.13 115)", 78 * k),
        glow("90% 80%", "94% 8%", "oklch(0.8 0.12 165)", 66 * k),
        glow("120% 60%", "50% 112%", "oklch(0.66 0.12 150)", 55 * k),
      ];
    case "rose":
      return [
        glow("85% 80%", "0% 4%", "oklch(0.8 0.13 5)", 82 * k),
        glow("80% 80%", "100% 96%", "oklch(0.82 0.12 45)", 74 * k),
        glow("60% 55%", "88% 4%", "oklch(0.8 0.12 335)", 62 * k),
      ];
    case "lavender":
      return [
        glow("95% 90%", "0% 0%", "oklch(0.76 0.14 305)", 86 * k),
        glow("85% 85%", "100% 100%", "oklch(0.78 0.12 265)", 88 * k),
      ];
    case "mint":
      return [
        glow("95% 90%", "100% 0%", "oklch(0.84 0.13 165)", 88 * k),
        glow("90% 85%", "0% 100%", "oklch(0.83 0.11 205)", 80 * k),
      ];
    case "dunes":
      return [
        glow("60% 55%", "78% 22%", "oklch(0.87 0.14 80)", 90 * k),
        glow("120% 85%", "20% -10%", "oklch(0.84 0.09 45)", 68 * k),
      ];
    case "peaks":
      return [
        glow("90% 65%", "30% 45%", "oklch(0.82 0.11 35)", 72 * k),
        glow("120% 85%", "80% -10%", "oklch(0.77 0.1 255)", 84 * k),
      ];
    case "waves":
      return [
        glow("115% 95%", "50% 114%", "var(--primary)", dark ? 32 : 30),
        glow("80% 60%", "88% -12%", "var(--primary)", dark ? 18 : 16),
      ];
    case "contours":
      return [
        glow("70% 70%", "70% 40%", "var(--primary)", dark ? 26 : 22),
        glow("60% 60%", "10% 90%", "var(--primary)", dark ? 18 : 14),
      ];
    case "prism":
      return [
        glow("60% 80%", "0% 0%", "oklch(0.82 0.13 20)", 74 * k),
        glow("55% 75%", "50% -12%", "oklch(0.88 0.13 95)", 66 * k),
        glow("60% 80%", "100% 0%", "oklch(0.82 0.13 160)", 70 * k),
        glow("70% 75%", "100% 104%", "oklch(0.74 0.14 255)", 76 * k),
        glow("70% 75%", "0% 104%", "oklch(0.74 0.15 315)", 72 * k),
      ];
    case "stars":
      return [
        glow("120% 75%", "50% 115%", "oklch(0.52 0.17 278)", 66),
        glow("70% 60%", "85% -10%", "oklch(0.5 0.13 235)", 40),
      ];
    case "dots":
    case "plain":
      return [];
  }
}

/** A line of soft hills across a 1200 × 800 page, closed at the bottom. */
function hills(base: number, height: number, waves: number, shift: number): string {
  const points = Array.from({ length: 41 }, (_, i) => {
    const x = i * 30;
    const t = (i / 40) * Math.PI * 2 * waves + shift;
    return `${x},${(base - height * (Math.sin(t) + 0.35 * Math.sin(2.3 * t + 1))).toFixed(1)}`;
  });
  return `M0,800 L${points.join(" L")} L1200,800 Z`;
}

const RIDGES = [
  "M0,800 V560 L110,500 L190,545 L330,410 L420,480 L520,430 L660,540 L770,455 L880,390 L990,480 L1090,430 L1200,500 V800 Z",
  "M0,800 V640 L90,600 L230,520 L340,600 L450,560 L590,640 L720,560 L830,610 L960,510 L1080,600 L1200,560 V800 Z",
  "M0,800 V720 L150,650 L290,700 L430,630 L600,710 L760,650 L900,700 L1050,640 L1200,690 V800 Z",
];

const DUNES = [hills(560, 46, 1.1, 0.4), hills(630, 40, 0.9, 2.4), hills(715, 34, 1.2, 4.2)];
const SEA = [
  hills(520, 16, 1.6, 0.2),
  hills(590, 18, 1.9, 2.1),
  hills(660, 16, 2.2, 4),
  hills(730, 14, 1.8, 5.4),
];

/** Fir trees along a line, each a little different. */
function wood(base: number, height: number, step: number, seed: number): string {
  let s = seed;
  const next = () => (s = (s * 16807) % 2147483647) / 2147483647;
  const points = [`0,${base}`];
  for (let x = 0; x < 1200;) {
    const w = step * (0.75 + next() * 0.6);
    const top = base - height * (0.55 + next() * 0.6);
    points.push(`${x.toFixed(0)},${base}`, `${(x + w / 2).toFixed(0)},${top.toFixed(0)}`);
    x += w;
    points.push(`${x.toFixed(0)},${base}`);
  }
  return `M0,800 L${points.join(" L")} L1200,${base} V800 Z`;
}
const WOODS = [wood(610, 150, 58, 11), wood(690, 170, 76, 23), wood(770, 190, 98, 41)];

/** Level lines, like the ones left by water on the sand. */
const WAVES = Array.from({ length: 15 }, (_, line) => {
  const points = Array.from({ length: 41 }, (_, i) => {
    const t = (i / 40) * Math.PI * 2;
    const y =
      330 +
      line * 34 +
      (30 + line * 2.4) * Math.sin(t * 0.9 + line * 0.22) +
      14 * Math.sin(t * 2.1 + line * 0.35);
    return `${i * 30},${y.toFixed(1)}`;
  });
  return `M${points.join(" L")}`;
});

/** Those of a map, around two hills. */
const CONTOURS = [
  { x: 820, y: 300, rings: 13, shift: 0 },
  { x: 150, y: 720, rings: 9, shift: 2 },
].flatMap(({ x, y, rings, shift }) =>
  Array.from({ length: rings }, (_, ring) => {
    const r = 34 + ring * 40;
    const points = Array.from({ length: 73 }, (_, i) => {
      const a = (i / 72) * Math.PI * 2;
      const wobble =
        1 + 0.13 * Math.sin(3 * a + shift + ring * 0.12) + 0.07 * Math.sin(5 * a - ring * 0.2);
      return `${(x + 1.35 * r * wobble * Math.cos(a)).toFixed(1)},${(y + r * wobble * Math.sin(a)).toFixed(1)}`;
    });
    return `M${points.join(" L")} Z`;
  }),
);

/** Always the same stars. */
const STARS = (() => {
  let seed = 7;
  const next = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  return Array.from({ length: 170 }, () => ({
    x: Math.round(next() * 1200),
    y: Math.round(next() ** 1.25 * 760),
    r: +(0.5 + next() ** 4 * 1.5).toFixed(2),
    o: +(0.25 + next() * 0.7).toFixed(2),
  }));
})();

/** The colors of the shapes, from the farthest. */
const LAYERS: Partial<Record<BackdropId, { paths: string[]; light: string[]; dark: string[] }>> = {
  dunes: {
    paths: DUNES,
    light: ["oklch(0.92 0.06 75)", "oklch(0.88 0.08 65)", "oklch(0.83 0.1 55)"],
    dark: ["oklch(0.31 0.05 62)", "oklch(0.27 0.046 52)", "oklch(0.23 0.036 42)"],
  },
  peaks: {
    paths: RIDGES,
    light: ["oklch(0.89 0.045 255)", "oklch(0.83 0.065 255)", "oklch(0.76 0.08 255)"],
    dark: ["oklch(0.31 0.045 260)", "oklch(0.265 0.042 262)", "oklch(0.22 0.032 265)"],
  },
  ocean: {
    paths: SEA,
    light: [
      "oklch(0.85 0.075 220 / 0.75)",
      "oklch(0.78 0.1 228 / 0.7)",
      "oklch(0.7 0.12 236 / 0.65)",
      "oklch(0.62 0.13 244 / 0.6)",
    ],
    dark: [
      "oklch(0.36 0.07 225 / 0.7)",
      "oklch(0.31 0.07 232 / 0.75)",
      "oklch(0.26 0.06 240 / 0.8)",
      "oklch(0.21 0.05 248 / 0.85)",
    ],
  },
  forest: {
    paths: WOODS,
    light: ["oklch(0.86 0.06 155)", "oklch(0.76 0.08 155)", "oklch(0.64 0.09 155)"],
    dark: ["oklch(0.3 0.04 160)", "oklch(0.25 0.04 160)", "oklch(0.2 0.03 160)"],
  },
};

/** Every seventh shines: in a few groups, each a layer that only fades. */
const SHINING = [0, 1, 2].map((group) => STARS.filter((_, i) => i % 7 === 0 && i % 3 === group));

const Star = ({ x, y, r, o }: (typeof STARS)[number]) => (
  <circle cx={x} cy={y} r={r} fill="white" opacity={o} />
);

const starry = (id: BackdropId, theme: Theme) =>
  id === "stars" || (id === "nebula" && theme === "dark");

function Shapes({ id, theme, alive }: { id: BackdropId; theme: Theme; alive: boolean }) {
  const dark = theme === "dark";
  const layers = LAYERS[id];
  if (layers) return layers.paths.map((d, i) => <path key={d} d={d} fill={layers[theme][i]} />);
  if (id === "waves" || id === "contours")
    return (id === "waves" ? WAVES : CONTOURS).map((d, i) => (
      <path
        key={d}
        d={d}
        fill="none"
        stroke="var(--primary)"
        strokeWidth={1.3}
        opacity={id === "waves" ? (dark ? 0.2 : 0.18) + i * 0.02 : dark ? 0.32 : 0.28}
      />
    ));
  if (starry(id, theme))
    return STARS.map((s, i) => (alive && i % 7 === 0 ? null : <Star key={i} {...s} />));
  return null;
}

const DOTS: CSSProperties = {
  backgroundImage: "radial-gradient(circle, currentColor 1.2px, transparent 1.6px)",
  backgroundSize: "22px 22px",
  maskImage: "radial-gradient(120% 100% at 50% 0%, black, transparent 90%)",
};

const PAGE = {
  viewBox: "0 0 1200 800",
  preserveAspectRatio: "xMidYMax slice",
} as const;

export function Backdrop({
  id,
  theme,
  moment,
  alive = false,
  soft = false,
  className,
}: {
  id: BackdropId;
  theme: Theme;
  moment: Moment;
  /** Its lights drift slowly and some stars shine. */
  alive?: boolean;
  /**
   * Out of focus, behind the windows. The blur is part of the drawing, made once: as a filter of
   * the page it would be made again at each frame of whatever moves in the app. The lights are
   * soft already, and dots would only become a flat color.
   */
  soft?: boolean;
  className?: string;
}) {
  const blur = useId();
  const lights = light(id, theme, moment);
  return (
    <div
      aria-hidden
      data-backdrop={id}
      className={cn("pointer-events-none absolute inset-0 overflow-hidden", className)}
      style={{ background: PAPER[theme] }}
    >
      {/* Larger than the page, so that it can move. */}
      {lights.map((background, i) => (
        <div
          key={i}
          className={cn("absolute", alive ? "drift -inset-[7%]" : "inset-0")}
          style={{
            background,
            ...(alive && {
              animationDuration: `${26 + i * 9}s`,
              animationDirection: i % 2 ? "alternate-reverse" : "alternate",
            }),
          }}
        />
      ))}
      {id === "dots" ? (
        !soft && (
          <div
            className={cn("absolute inset-0", theme === "dark" ? "text-white/20" : "text-black/22")}
            style={DOTS}
          />
        )
      ) : (
        <svg {...PAGE} className="absolute inset-0 size-full">
          {soft && (
            <filter id={blur} x="-10%" y="-10%" width="120%" height="120%">
              <feGaussianBlur stdDeviation="32" />
            </filter>
          )}
          <g filter={soft ? `url(#${blur})` : undefined}>
            <Shapes id={id} theme={theme} alive={alive} />
          </g>
        </svg>
      )}
      {alive &&
        starry(id, theme) &&
        SHINING.map((stars, i) => (
          <svg
            key={i}
            {...PAGE}
            className="twinkle absolute inset-0 size-full"
            style={{ animationDelay: `${i * -1.7}s` }}
          >
            {stars.map((s, n) => (
              <Star key={n} {...s} />
            ))}
          </svg>
        ))}
    </div>
  );
}
