// Mozilla Readability (Firefox's reader view) on a saved page, as Markdown:
// the tool scripts/qa.py compares Termantula's --extract with.
//
//     NODE_PATH=target/qa-node/node_modules node scripts/readability.cjs page.html https://example.com/page
//
// Needs, in target/qa-node: npm install @mozilla/readability jsdom turndown turndown-plugin-gfm
// jsdom runs none of the page's scripts and loads nothing, so this is offline.

const fs = require("fs");
const { JSDOM } = require("jsdom");
const { Readability } = require("@mozilla/readability");
const TurndownService = require("turndown");
const { gfm } = require("turndown-plugin-gfm");

const [file, url] = process.argv.slice(2);
if (!file) {
  console.error("usage: readability.cjs <file.html> [<url>]");
  process.exit(2);
}
const html = fs.readFileSync(file, "utf8");
// The URL makes relative links resolve against the page's real address.
const dom = new JSDOM(html, url ? { url } : {});
const article = new Readability(dom.window.document).parse();
if (!article) {
  console.error("Readability found no article");
  process.exit(1);
}
const turndown = new TurndownService({ headingStyle: "atx", codeBlockStyle: "fenced" });
turndown.use(gfm);
const title = article.title ? `# ${article.title}\n\n` : "";
process.stdout.write(title + turndown.turndown(article.content) + "\n");
