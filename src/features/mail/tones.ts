/** Colors of the action icons under the pointer (docs/UI_SPEC.md §4.1): green to archive, red
 * for the trash, brown for the spam, yellow for the star, violet for "Ricorda dopo", orange to put in a
 * folder or label, the accent for everything else. Fingers have no pointer: on a phone they always have it. */
export type Tone = "success" | "destructive" | "warning" | "later" | "organize" | "primary";

export const TONE: Record<Tone, string> = {
  success: "phone:text-success hover:bg-success/12 hover:text-success dark:hover:bg-success/16",
  destructive:
    "phone:text-destructive hover:bg-destructive/12 hover:text-destructive dark:hover:bg-destructive/16",
  warning: "phone:text-warning hover:bg-warning/16 hover:text-warning dark:hover:bg-warning/16",
  later: "phone:text-later hover:bg-later/12 hover:text-later dark:hover:bg-later/16",
  organize:
    "phone:text-organize hover:bg-organize/14 hover:text-organize dark:hover:bg-organize/16",
  primary: "phone:text-primary hover:bg-primary/10 hover:text-primary dark:hover:bg-primary/16",
};
