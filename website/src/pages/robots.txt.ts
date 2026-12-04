import type { APIRoute } from "astro";

// robots.txt for the configured site and base. On a GitHub Pages *project* site
// crawlers only read robots.txt at the domain root, so this file matters when the site
// is served from its own domain (PERSISTORA_BASE=/); it is harmless otherwise.
export const GET: APIRoute = ({ site }) => {
  const sitemap = new URL(`${import.meta.env.BASE_URL.replace(/\/?$/, "/")}sitemap-index.xml`, site);
  return new Response(`User-agent: *\nAllow: /\n\nSitemap: ${sitemap.href}\n`, {
    headers: { "Content-Type": "text/plain; charset=utf-8" },
  });
};
