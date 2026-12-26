import { AnimatePresence, motion } from "motion/react";

import { useBack } from "@/lib/phone";

/** Something that takes the whole screen of a phone, over what it was opened from. */
export function PhonePage({
  open,
  onBack,
  children,
}: {
  open: boolean;
  onBack: () => void;
  children: React.ReactNode;
}) {
  useBack(open, onBack);
  return (
    <AnimatePresence initial={false}>
      {open && (
        <motion.div
          className="fixed inset-0 z-20 bg-island pr-[var(--inset-right)] pb-[var(--inset-bottom)] pl-[var(--inset-left)]"
          initial={{ opacity: 0, x: 48 }}
          animate={{ opacity: 1, x: 0 }}
          exit={{ opacity: 0, transition: { duration: 0.08 } }}
          transition={{ duration: 0.18, ease: [0.2, 0.8, 0.2, 1] }}
        >
          {children}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
