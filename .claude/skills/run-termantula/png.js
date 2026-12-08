// Screenshots the <pre> of an HTML file made by ansi2html.py.
// Usage: node png.js page.html out.png
const { chromium } = require('playwright');
(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ deviceScaleFactor: 2, viewport: { width: 1600, height: 1200 } });
  await page.goto('file://' + require('path').resolve(process.argv[2]));
  await page.locator('pre').screenshot({ path: process.argv[3] });
  await browser.close();
})();
