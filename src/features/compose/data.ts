/** Drafts, signatures and templates through TanStack Query. */
import { useQuery, type QueryClient } from "@tanstack/react-query";

import { api } from "@/lib/tauri";

export const composeKeys = {
  drafts: ["compose", "drafts"] as const,
  signatures: ["compose", "signatures"] as const,
  templates: ["compose", "templates"] as const,
  addresses: (text: string) => ["compose", "addresses", text] as const,
};

export const useDrafts = () =>
  useQuery({ queryKey: composeKeys.drafts, queryFn: api.compose.list }).data ?? [];

export const useSignatures = () =>
  useQuery({ queryKey: composeKeys.signatures, queryFn: api.compose.signatures }).data ?? [];

export const useTemplates = () =>
  useQuery({ queryKey: composeKeys.templates, queryFn: api.compose.templates }).data ?? [];

export const refreshDrafts = (client: QueryClient) =>
  client.invalidateQueries({ queryKey: composeKeys.drafts });

export function readFile(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = () => reject(reader.error ?? new Error("unreadable file"));
    reader.readAsDataURL(file);
  });
}

/** Stores a file in the backend, ready to be attached. */
export async function storeFile(file: File) {
  const url = await readFile(file);
  return api.compose.addFile(file.name, file.type, url.slice(url.indexOf(",") + 1));
}
