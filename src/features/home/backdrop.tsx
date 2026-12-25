/** What is behind the Home: soft light and simple shapes, drawn here (docs/UI_SPEC.md §10.1). */
import type { CSSProperties } from "react";

import type { Backdrop as BackdropId } from "@/lib/bindings";
import { cn } from "@/lib/utils";

import type { Moment } from "./greeting";

type Theme = "light" | "dark";

const PAPER: Record<Theme, string> = {
  light: "oklch(0.995 0.001 265)",
  dark: "oklch(0.185 0.005 265)",
};

const glow = (size: string, at: string, color: string, strength: number, end = 72) =>
  `radial-gradient(${size} at ${at}, color-mix(in oklch, ${color} ${strength}%, transparent), transparent ${end}%)`;

/** The two lights of the sky, which change with the hour. */
const SKY: Record<Moment, [string, string]> = {
  morning: ["oklch(0.86 0.09 70)", "oklch(0.85 0.07 230)"],
  afternoon: ["oklch(0.87 0.07 215)", "oklch(0.88 0.08 95)"],
  evening: ["oklch(0.82 0.1 40)", "oklch(0.78 0.1 320)"],
  night: ["oklch(0.76 0.09 280)", "oklch(0.8 0.07 250)"],
};

function light(id: BackdropId, theme: Theme, moment: Moment): string[] {
  const k = theme === "dark" ? 0.38 : 1;
  switch (id) {
    case "sky": {
      const [a, b] = SKY[moment];
      return [glow("90% 70%", "12% -10%", a, 70 * k, 70), glow("90% 80%", "92% 0%", b, 70 * k)];
    }
    case "dawn":
      return [
        glow("70% 60%", "50% 112%", "oklch(0.85 0.12 60)", 85 * k),
        glow("120% 75%", "50% 118%", "oklch(0.8 0.1 10)", 65 * k),
        glow("90% 60%", "85% -15%", "oklch(0.86 0.06 290)", 45 * k),
      ];
    case "lavender":
      return [
        glow("90% 85%", "0% 0%", "oklch(0.83 0.09 305)", 65 * k),
        glow("80% 80%", "100% 100%", "oklch(0.86 0.07 265)", 70 * k),
      ];
    case "mint":
      return [
        glow("90% 85%", "100% 0%", "oklch(0.88 0.08 165)", 70 * k),
        glow("85% 80%", "0% 100%", "oklch(0.88 0.07 200)", 60 * k),
      ];
    case "dunes":
      return [
        glow("60% 55%", "78% 22%", "oklch(0.89 0.09 80)", 70 * k),
        glow("120% 80%", "20% -10%", "oklch(0.88 0.05 50)", 45 * k),
      ];
    case "peaks":
      return [
        glow("90% 65%", "30% 45%", "oklch(0.88 0.06 30)", 50 * k),
        glow("120% 80%", "80% -10%", "oklch(0.85 0.06 250)", 60 * k),
      ];
    case "waves":
      return [glow("110% 90%", "50% 115%", "var(--primary)", theme === "dark" ? 16 : 14)];
    case "stars":
      return [
        glow("120% 70%", "50% 115%", "oklch(0.5 0.11 275)", 45),
        glow("70% 60%", "85% -10%", "oklch(0.5 0.09 230)", 22),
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

/** Always the same stars. */
const STARS = (() => {
  let seed = 7;
  const next = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  return Array.from({ length: 150 }, () => ({
    x: Math.round(next() * 1200),
    y: Math.round(next() ** 1.25 * 760),
    r: +(0.5 + next() ** 4 * 1.4).toFixed(2),
    o: +(0.2 + next() * 0.65).toFixed(2),
  }));
})();

function Shapes({ id, theme }: { id: BackdropId; theme: Theme }) {
  const dark = theme === "dark";
  if (id === "dunes" || id === "peaks") {
    const paths = id === "dunes" ? DUNES : RIDGES;
    const colors =
      id === "dunes"
        ? dark
          ? ["oklch(0.27 0.03 60)", "oklch(0.24 0.028 50)", "oklch(0.21 0.022 40)"]
          : ["oklch(0.945 0.035 75)", "oklch(0.915 0.05 65)", "oklch(0.88 0.06 55)"]
        : dark
          ? ["oklch(0.27 0.025 260)", "oklch(0.235 0.024 262)", "oklch(0.205 0.018 265)"]
          : ["oklch(0.93 0.025 255)", "oklch(0.885 0.035 255)", "oklch(0.835 0.045 255)"];
    return paths.map((d, i) => <path key={d} d={d} fill={colors[i]} />);
  }
  if (id === "waves")
    return WAVES.map((d, i) => (
      <path
        key={d}
        d={d}
        fill="none"
        stroke="var(--primary)"
        strokeWidth={1.2}
        opacity={(dark ? 0.12 : 0.1) + i * 0.014}
      />
    ));
  if (id === "stars")
    return STARS.map((s, i) => (
      <circle key={i} cx={s.x} cy={s.y} r={s.r} fill="white" opacity={s.o} />
    ));
  return null;
}

const DOTS: CSSProperties = {
  backgroundImage: "radial-gradient(circle, currentColor 1px, transparent 1.4px)",
  backgroundSize: "22px 22px",
  maskImage: "radial-gradient(120% 100% at 50% 0%, black, transparent 85%)",
};

export function Backdrop({
  id,
  theme,
  moment,
  className,
}: {
  id: BackdropId;
  theme: Theme;
  moment: Moment;
  className?: string;
}) {
  return (
    <div
      aria-hidden
      data-backdrop={id}
      className={cn("pointer-events-none absolute inset-0 overflow-hidden", className)}
      style={{ background: [...light(id, theme, moment), PAPER[theme]].join(", ") }}
    >
      {id === "dots" ? (
        <div
          className={cn("absolute inset-0", theme === "dark" ? "text-white/12" : "text-black/14")}
          style={DOTS}
        />
      ) : (
        <svg
          viewBox="0 0 1200 800"
          preserveAspectRatio="xMidYMax slice"
          className="absolute inset-0 size-full"
        >
          <Shapes id={id} theme={theme} />
        </svg>
      )}
    </div>
  );
}
