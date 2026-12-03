/** Prefix a site-internal path with the configured base (e.g. "/COGNIVEX/"). */
export function withBase(path: string): string {
  const base = import.meta.env.BASE_URL.endsWith("/") ? import.meta.env.BASE_URL : `${import.meta.env.BASE_URL}/`;
  return base + path.replace(/^\/+/, "");
}

export const REPO = "https://github.com/vsakati6691/COGNIVEX";

/** Link to a file or directory on the repository's main branch. */
export function repoFile(path: string): string {
  return `${REPO}/blob/main/${path.replace(/^\/+/, "")}`;
}
