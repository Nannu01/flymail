import { Menu } from "lucide-react";

import { Button } from "@/components/ui/button";
import { isPhone } from "@/lib/platform";
import { cn } from "@/lib/utils";

import { usePhoneUi } from "./store";

/** Opens the side menu; nothing on a computer, where the sidebar is always there. */
export function MenuButton({ className }: { className?: string }) {
  const setMenu = usePhoneUi((s) => s.setMenu);
  if (!isPhone) return null;
  return (
    <Button
      variant="ghost"
      size="icon-sm"
      aria-label="Menu"
      className={cn("-ml-2 shrink-0 text-muted-foreground", className)}
      onClick={() => setMenu(true)}
    >
      <Menu />
    </Button>
  );
}
