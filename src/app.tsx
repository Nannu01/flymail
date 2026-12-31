import { useQuery } from "@tanstack/react-query";
import { DatabaseZap, KeyRound, LockKeyhole, RefreshCw } from "lucide-react";
import { MotionConfig } from "motion/react";
import { useEffect } from "react";

import { Button } from "@/components/ui/button";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { AiInk } from "@/features/ai/spark";
import { PhoneShell } from "@/features/phone/phone-shell";
import { AppShell } from "@/features/shell/app-shell";
import type { DbFailure } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { listening } from "@/lib/ready";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { useApplyAppearance } from "@/lib/theme";

export function App() {
  useApplyAppearance();
  const still = useSettings().appearance.reduceMotion;
  const info = useQuery({ queryKey: ["app-info"], queryFn: api.appInfo, staleTime: Infinity });

  // Show the (initially hidden) window once the first real screen is committed. Not
  // requestAnimationFrame: a hidden WebView does not paint, so it would never fire.
  useEffect(() => {
    if (!info.isFetched) return;
    const id = setTimeout(() => {
      void listening()
        .then(() => api.frontendReady())
        .catch(() => undefined);
    }, 0);
    return () => clearTimeout(id);
  }, [info.isFetched]);

  if (!info.data) return <div className="h-full bg-canvas" />;
  const db = info.data.database;

  return (
    <MotionConfig reducedMotion={still ? "always" : "user"}>
      <TooltipProvider delayDuration={500}>
        <AiInk />
        {db.status !== "ready" ? (
          <DatabaseError failure={db} />
        ) : isPhone ? (
          <PhoneShell />
        ) : (
          <AppShell />
        )}
        <Toaster
          position="bottom-center"
          {...(isPhone && {
            // Over the sections and the button to write.
            mobileOffset: { bottom: "calc(var(--inset-bottom) + 5rem)" },
          })}
        />
      </TooltipProvider>
    </MotionConfig>
  );
}

const FAILURE_TEXT: Record<
  DbFailure["reason"],
  { title: string; body: string; icon: typeof KeyRound }
> = {
  keyMissing: {
    title: "Chiave del database non trovata",
    body: isPhone
      ? "Il database esiste ma la sua chiave non è più nel telefono, e senza non si può leggere. Cancella i dati di Flymail dalle impostazioni di Android e ricollega gli account: la posta si riscarica."
      : "Il database esiste ma la sua chiave non è più nel portachiavi del sistema. Senza la chiave i dati locali non si possono leggere: se l'hai rimossa per errore, ripristinala dal backup del portachiavi. In alternativa puoi ripartire da zero, perché la posta si riscarica dagli account.",
    icon: KeyRound,
  },
  wrongKey: {
    title: "Chiave del database non valida",
    body: isPhone
      ? "La chiave nel telefono non apre il database. Cancella i dati di Flymail dalle impostazioni di Android e ricollega gli account: la posta si riscarica."
      : "La chiave nel portachiavi non apre il database. Può succedere se il portachiavi è stato ripristinato da un altro computer.",
    icon: LockKeyhole,
  },
  tooNew: {
    title: "Database creato da una versione più recente",
    body: "Questo database è stato aggiornato da una versione di Flymail più nuova di quella installata. Aggiorna Flymail per continuare.",
    icon: DatabaseZap,
  },
  keychainUnavailable: {
    title: isPhone ? "Deposito sicuro non disponibile" : "Portachiavi non disponibile",
    body: isPhone
      ? "Flymail tiene la chiave del database nel deposito sicuro di Android, che ora non risponde. Sblocca il telefono e riprova."
      : "Flymail tiene la chiave del database nel portachiavi del sistema (Portachiavi su macOS, Gestione credenziali su Windows), che ora non risponde. Sblocca il portachiavi e riprova.",
    icon: KeyRound,
  },
  other: {
    title: "Impossibile aprire il database",
    body: "Si è verificato un errore aprendo il database locale.",
    icon: DatabaseZap,
  },
};

function DatabaseError({ failure }: { failure: DbFailure }) {
  const text = FAILURE_TEXT[failure.reason];
  const Icon = text.icon;
  return (
    <div className="flex h-full items-center justify-center bg-canvas p-6" data-tauri-drag-region>
      <div className="flex max-w-lg flex-col items-start gap-4 rounded-island border bg-island p-8 shadow-island">
        <div className="flex size-11 items-center justify-center rounded-xl bg-destructive/10 text-destructive">
          <Icon className="size-5" />
        </div>
        <h1 className="font-display text-xl font-semibold tracking-tight">{text.title}</h1>
        <p className="text-sm leading-6 text-muted-foreground">{text.body}</p>
        <pre className="w-full overflow-x-auto rounded-lg bg-muted px-3 py-2 font-mono text-xs text-muted-foreground">
          {failure.message}
        </pre>
        <Button variant="outline" onClick={() => window.location.reload()}>
          <RefreshCw /> Riprova
        </Button>
      </div>
    </div>
  );
}
