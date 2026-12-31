import { AnimatePresence, motion } from "motion/react";

import { isPhone } from "@/lib/platform";

/**
 * Behind a window of a phone that is not modal. A modal one locks the page underneath, and the
 * engine of Android paints the whole list again: it is seen as a flash. The veil is enough to
 * keep fingers off it. On a computer windows have their own.
 */
export function Veil({ open }: { open: boolean }) {
  if (!isPhone) return null;
  return (
    <AnimatePresence>
      {open && (
        <motion.div
          aria-hidden
          className="fixed inset-0 z-40 bg-black/50"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.18, ease: "easeOut" }}
        />
      )}
    </AnimatePresence>
  );
}
