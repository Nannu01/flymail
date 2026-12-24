/** What the open message list offers to keyboard shortcuts and actions. */
import type { FolderRole, ThreadSummary } from "./types";

export type ListController = {
  /** Selects the conversation `delta` rows away. */
  move: (delta: number) => void;
  /** Jumps to the next or previous Smart Inbox section. False if there are none. */
  moveSection: (delta: number) => boolean;
  /** Conversations in display order (all the loaded ones). */
  ids: () => number[];
  thread: (id: number) => ThreadSummary | undefined;
  role: () => FolderRole;
  focus: () => void;
};

export const listController: { current: ListController | null } = { current: null };

/** What the open conversation offers to the shortcuts. False when it does not apply. */
export type ReaderController = {
  reply: (mode: "reply" | "replyAll" | "forward") => boolean;
  /** Goes to the next or previous message of the conversation. */
  step: (delta: number) => boolean;
};

export const readerController: { current: ReaderController | null } = { current: null };
