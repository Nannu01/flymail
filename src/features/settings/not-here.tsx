/** A section that is there so that the list is the same everywhere, but says nothing here. */
import { MonitorSmartphone, type LucideIcon } from "lucide-react";

export function NotHere({ icon: Icon, text }: { icon: LucideIcon; text: string }) {
  return (
    <div className="flex flex-col items-center gap-3 rounded-2xl border border-dashed px-6 py-12 text-center">
      <span className="relative flex size-14 items-center justify-center rounded-2xl bg-hover text-muted-foreground">
        <Icon className="size-7" strokeWidth={1.5} />
        <MonitorSmartphone
          className="absolute -right-2 -bottom-2 size-6 rounded-full border-2 border-background bg-background text-primary"
          strokeWidth={2}
        />
      </span>
      <h3 className="text-base font-semibold">Non si applica a questo dispositivo</h3>
      <p className="max-w-sm text-sm text-muted-foreground">{text}</p>
    </div>
  );
}
