import { chromium } from "playwright";
import { readdir, writeFile, unlink } from "node:fs/promises";
const b = await chromium.launch();
const p = await b.newPage({ viewport: { width: 1320, height: 1 } });
const files = await readdir("screenshots");
for (const [w, theme, lang] of [
  [900, "dark", "ru"],
  [1100, "light", "en"],
  [900, "light", "en"],
  [1100, "dark", "ru"],
]) {
  const prefix = w + "x" + (w === 900 ? 600 : 720) + "-" + theme + "-" + lang;
  const names = files.filter((f) => f.startsWith(prefix) && f.endsWith(".png"));
  if (!names.length) continue;
  await writeFile(
    "screenshots/review.html",
    "<style>body{margin:0;background:#888}img{width:438px;margin:1px;vertical-align:top}</style>" +
      names.map((f) => '<img src="' + f + '">').join(""),
  );
  await p.goto("file://" + process.cwd() + "/screenshots/review.html");
  await p.screenshot({
    path: "screenshots/review-" + prefix + ".png",
    fullPage: true,
  });
}
await unlink("screenshots/review.html");
await b.close();
