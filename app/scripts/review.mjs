import { chromium } from "playwright";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const files = (await readFile("screenshots/files.txt", "utf8"))
  .trim()
  .split("\n");
const groups = new Map();
for (const file of files) {
  const prefix = file.match(/^(.*?-(dark|light)-(ru|en))-/)[1];
  if (!groups.has(prefix)) groups.set(prefix, []);
  groups.get(prefix).push(file);
}
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1320, height: 1 } });
  await page.goto(pathToFileURL("screenshots/files.txt").href);
  for (const [prefix, names] of groups) {
    await page.setContent(
      "<style>body{margin:0;background:#888}img{width:438px;margin:1px;vertical-align:top}</style>" +
        names
          .map((file) => '<img src="' + pathToFileURL(file).href + '">')
          .join(""),
    );
    await page.evaluate(() =>
      Promise.all([...document.images].map((img) => img.decode())),
    );
    await page.screenshot({
      path: prefix.replace("screenshots/", "screenshots/review-") + ".png",
      fullPage: true,
    });
  }
} finally {
  await browser.close();
}
