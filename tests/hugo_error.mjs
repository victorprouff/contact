// Exécute le script généré par le shortcode contact-error dans un faux DOM,
// pour une liste d'URL, et vérifie le texte affiché.
// Usage : node tests/hugo_error.mjs <page.html> <cas.json>
import { readFileSync } from "node:fs";

const [page, casesFile] = process.argv.slice(2);
const html = readFileSync(page, "utf8");
const cases = JSON.parse(readFileSync(casesFile, "utf8"));

const fallback = html.match(/<p class="contact-error" data-contact-error>([^<]*)<\/p>/);
if (!fallback) throw new Error(`paragraphe contact-error introuvable dans ${page}`);
const script = html.match(/<script>([\s\S]*?)<\/script>/)[1];
const decode = (s) => s.replace(/&#39;/g, "'").replace(/&#34;/g, '"').replace(/&amp;/g, "&");

let failures = 0;
for (const { search, expected } of cases) {
  const el = { textContent: decode(fallback[1]) };
  const window = { location: { search } };
  const document = { querySelectorAll: () => [el] };
  new Function("window", "document", script)(window, document);
  const ok = el.textContent === expected;
  if (!ok) failures++;
  console.log(`${ok ? "ok  " : "FAIL"} ${search || "(sans paramètre)"}${ok ? "" : `\n     attendu : ${expected}\n     obtenu  : ${el.textContent}`}`);
}
process.exit(failures ? 1 : 0);
