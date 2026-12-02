import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

// Studio must never persist or leak credentials: browser storage APIs and console
// output are banned in application code (see docs/STUDIO.md, threat model).
const storageBan = [
  { name: "localStorage", message: "Studio writes nothing to browser storage (credentials stay in memory)." },
  { name: "sessionStorage", message: "Studio writes nothing to browser storage (credentials stay in memory)." },
  { name: "indexedDB", message: "Studio writes nothing to browser storage (credentials stay in memory)." },
];

export default tseslint.config(
  { ignores: ["dist", "node_modules", "playwright-report", "test-results"] },
  js.configs.recommended,
  ...tseslint.configs.strict,
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: { globals: globals.browser },
    plugins: { "react-hooks": reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "no-console": "error",
      "no-restricted-globals": ["error", ...storageBan],
      "no-restricted-properties": [
        "error",
        { object: "window", property: "localStorage", message: storageBan[0].message },
        { object: "window", property: "sessionStorage", message: storageBan[1].message },
        { object: "document", property: "cookie", message: "Studio sets no cookies." },
      ],
    },
  },
  {
    files: ["e2e/**/*.ts", "scripts/**/*.mjs", "*.config.ts", "*.config.js"],
    languageOptions: { globals: globals.node },
    rules: { "@typescript-eslint/no-non-null-assertion": "off" },
  },
);
