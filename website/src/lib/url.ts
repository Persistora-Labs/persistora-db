/** Prefix a site-internal path with the configured base (e.g. "/persistora-db/"). */
export function withBase(path: string): string {
  const base = import.meta.env.BASE_URL.endsWith("/") ? import.meta.env.BASE_URL : `${import.meta.env.BASE_URL}/`;
  return base + path.replace(/^\/+/, "");
}

export const REPO = "https://github.com/Persistora-Labs/persistora-db";

/** Link to a file or directory on the repository's main branch. */
export function repoFile(path: string): string {
  return `${REPO}/blob/main/${path.replace(/^\/+/, "")}`;
}
