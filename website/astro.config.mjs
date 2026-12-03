// @ts-check
import { defineConfig, passthroughImageService } from "astro/config";
import starlight from "@astrojs/starlight";

// Where the site is served. The defaults fit a GitHub Pages *project* site
// (https://vsakati6691.github.io/COGNIVEX/). Override both for a custom domain, e.g.
//   COGNIVEX_SITE=https://cognivex.example COGNIVEX_BASE=/ npm run build
const site = process.env.COGNIVEX_SITE || "https://vsakati6691.github.io";
const rawBase = process.env.COGNIVEX_BASE ?? "/COGNIVEX";
const base = rawBase === "" || rawBase === "/" ? "/" : `/${rawBase.replace(/^\/+|\/+$/g, "")}`;
const baseSlash = base === "/" ? "/" : `${base}/`;

const repo = "https://github.com/vsakati6691/COGNIVEX";
const ogImage = new URL(`${baseSlash}images/studio/05-conflict-assessment.png`, site).href;

export default defineConfig({
  site,
  base,
  // Every route ends in "/", so relative links between pages resolve the same way in
  // `astro dev`, `astro preview` and on GitHub Pages.
  trailingSlash: "always",
  output: "static",
  // No image processing service: images are committed, already-sized PNG/SVG files.
  image: { service: passthroughImageService() },
  integrations: [
    starlight({
      title: "Cognivex",
      description:
        "Open-source, governed memory infrastructure for autonomous AI agents: persistent, temporally aware memory with explainable retrieval on PostgreSQL + pgvector.",
      logo: { src: "./src/assets/logo.svg", alt: "Cognivex", replacesTitle: false },
      favicon: "/favicon.svg",
      social: [{ icon: "github", label: "Cognivex on GitHub", href: repo }],
      editLink: { baseUrl: `${repo}/edit/main/website/` },
      lastUpdated: false,
      credits: false,
      customCss: ["./src/styles/brand.css"],
      components: {
        Banner: "./src/components/AlphaBanner.astro",
      },
      head: [
        { tag: "meta", attrs: { property: "og:image", content: ogImage } },
        { tag: "meta", attrs: { property: "og:image:alt", content: "Cognivex Studio showing a deterministic conflict assessment between two agents' facts" } },
        { tag: "meta", attrs: { name: "twitter:image", content: ogImage } },
        { tag: "meta", attrs: { name: "theme-color", content: "#4f46e5" } },
      ],
      sidebar: [
        {
          label: "Overview",
          items: [
            { slug: "why" },
            { slug: "features" },
            { slug: "architecture" },
            { slug: "demo" },
            { slug: "docs" },
          ],
        },
        {
          label: "Get started",
          items: [{ slug: "quickstart" }, { slug: "docker" }, { slug: "kubernetes" }],
        },
        {
          label: "Build with Cognivex",
          items: [
            { slug: "studio" },
            { slug: "python-sdk" },
            { slug: "typescript-sdk" },
            { slug: "mcp" },
            { label: "API reference", link: "/api/" },
          ],
        },
        {
          label: "Trust and evidence",
          items: [{ slug: "security" }, { slug: "benchmarks" }, { slug: "comparisons" }, { slug: "roadmap" }],
        },
        {
          label: "Community",
          items: [{ slug: "contributing" }, { slug: "design-partners" }],
        },
      ],
    }),
  ],
});
