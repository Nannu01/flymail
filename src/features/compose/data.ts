/** Drafts, signatures and templates through TanStack Query. */
import { useQuery, type QueryClient } from "@tanstack/react-query";

import type { Draft_Serialize } from "@/lib/bindings";
import { readBase64 } from "@/lib/files";
import { api } from "@/lib/tauri";

export const composeKeys = {
  drafts: ["compose", "drafts"] as const,
  signatures: ["compose", "signatures"] as const,
  templates: ["compose", "templates"] as const,
  addresses: (text: string) => ["compose", "addresses", text] as const,
};

const NONE: Draft_Serialize[] = [];

/** What was written on this device; the drafts of an account are in its folder. */
export const useDrafts = () =>
  useQuery({ queryKey: composeKeys.drafts, queryFn: api.compose.list }).data ?? NONE;

export const useSignatures = () =>
  useQuery({ queryKey: composeKeys.signatures, queryFn: api.compose.signatures }).data ?? [];

export const useTemplates = () =>
  useQuery({ queryKey: composeKeys.templates, queryFn: api.compose.templates }).data ?? [];

export const refreshDrafts = (client: QueryClient) =>
  client.invalidateQueries({ queryKey: composeKeys.drafts });

/** Stores a file in the backend, ready to be attached. */
export async function storeFile(file: File) {
  return api.compose.addFile(file.name, file.type, await readBase64(file));
}
