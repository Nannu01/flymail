/** A file as a `data:` URL. */
export function readFile(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = () => reject(reader.error ?? new Error("unreadable file"));
    reader.readAsDataURL(file);
  });
}

export async function readBase64(file: Blob): Promise<string> {
  const url = await readFile(file);
  return url.slice(url.indexOf(",") + 1);
}
