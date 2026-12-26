import { isPhone } from "@/lib/platform";
import type { CommandError } from "@/lib/bindings";

/** What went wrong while connecting Google, in words the user can act on. */
export function googleErrorText(e: unknown): string {
  const kind = (e as CommandError | undefined)?.kind;
  switch (kind) {
    case "googleDenied":
      return "Hai annullato o rifiutato l'accesso nella pagina di Google.";
    case "googleTimeout":
      return "La pagina di Google è rimasta aperta troppo a lungo. Riprova.";
    case "googleBadClient":
      return (
        (e as CommandError).message ||
        "Google non riconosce l'ID client o il secret: controllali nella console."
      );
    case "googleMissingScopes":
      return "Nella pagina di Google non hai spuntato l'accesso a Gmail: riprova lasciando tutte le caselle selezionate.";
    case "googleWrongAccount":
      return "Hai scelto un altro account Google: entra con quello da ricollegare.";
    case "googleNoClient":
      return "Prima inserisci l'ID client e il secret del tuo progetto Google.";
    case "network":
      return "Non riesco a raggiungere Google. Controlla la connessione.";
    case "keychain":
      return isPhone
        ? "Il telefono non ha salvato le credenziali. Riprova."
        : "Il Portachiavi non ha salvato le credenziali. Riprova.";
    default:
      return "Il collegamento non è riuscito. Riprova.";
  }
}
