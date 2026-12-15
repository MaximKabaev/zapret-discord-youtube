import { chromium } from "playwright";
import { mkdir, writeFile } from "node:fs/promises";
await mkdir("screenshots", { recursive: true });
const browser = await chromium.launch();
const errors = [],
  files = [];
async function review(width, height, colorScheme, lang, platform) {
  const mac = platform === "macos";
  const p = await browser.newPage({ viewport: { width, height }, colorScheme });
  p.setDefaultTimeout(18000);
  const prefix =
    (mac ? "mac-" : "") + [width + "x" + height, colorScheme, lang].join("-");
  p.on("pageerror", (e) => errors.push(prefix + " " + e));
  const click = (s) => p.locator(s).first().click();
  const ready = () => p.locator("fieldset:not([disabled])").waitFor();
  async function nav(name) {
    await ready();
    await click('[data-page="' + name + '"]');
    await p.locator("main." + name).waitFor();
  }
  async function shot(name) {
    const path = "screenshots/" + prefix + "-" + name + ".png";
    await p.evaluate(() => document.fonts.ready);
    const overflow = await p.evaluate(() =>
      [...document.querySelectorAll("main,aside,dialog,button,.panel")]
        .filter(
          (x) =>
            x.scrollWidth > x.clientWidth + 2 ||
            (x.matches(".home") && x.scrollHeight > x.clientHeight + 2),
        )
        .map((x) => x.className),
    );
    if (overflow.length) errors.push([path, overflow]);
    await p.screenshot({ path, animations: "disabled" });
    files.push(path);
  }
  await p.goto(
    `http://localhost:1420/?lang=${lang}&platform=${platform}${mac ? "&firstRun" : ""}`,
  );
  await ready();
  if (!mac) await p.locator(".caution").waitFor();
  await shot(mac ? "home-install" : "home-off");
  await click("#power");
  await p.locator(".starting").waitFor();
  await shot("home-starting");
  await ready();
  await shot("home-on");
  await nav("strategy");
  await click(".strategyRow button");
  await ready();
  await nav("home");
  await shot("pending");
  await click(".banner .primary");
  await ready();
  await click("#power");
  await ready();
  if (mac) await shot("home-off");
  await nav("strategy");
  await shot("strategy");
  await click("#test");
  await p.locator("progress").waitFor();
  await p.waitForTimeout(1850);
  await shot("testing");
  await p.locator(".strategyRow .pill").first().waitFor();
  await shot("results");
  await nav("apps");
  await shot("apps");
  for (const [name, index] of [
    ["social", 1],
    ["games", 2],
  ]) {
    await p
      .locator(".apps h3")
      .nth(index)
      .evaluate((el) => {
        const main = el.closest("main");
        main.scrollTop += el.getBoundingClientRect().top - 78;
      });
    await shot(name);
  }
  await p.locator("main").evaluate((el) => (el.scrollTop = el.scrollHeight));
  await shot("addresses");
  await click('[aria-label="WARDOGS"]');
  await shot("game");
  await p.keyboard.press("Escape");
  await p.locator("main").evaluate((el) => (el.scrollTop = 0));
  const search = p.getByRole("searchbox");
  await search.fill("fbcdn.net");
  await shot("search");
  await click(".preset .link");
  await shot("best-effort");
  await p.keyboard.press("Escape");
  await search.fill("");
  await click("#add");
  await p.fill("textarea", "https://example.org/page\n192.0.2.5\nyoutube.com");
  await click("dialog .primary");
  await p.locator(".choice").first().waitFor();
  await shot("add");
  await click("dialog .primary");
  await ready();
  await click("#learn");
  await p.locator("dialog select").first().waitFor();
  await shot("learn");
  await p.locator("dialog select").last().selectOption("5");
  await click("dialog .primary");
  await p.locator("dialog .choice").first().waitFor();
  await shot("learning");
  await p
    .locator("dialog strong")
    .filter({ hasText: /Finished|Сбор завершён/ })
    .waitFor();
  await click(".choice input:not(:disabled)");
  await shot("learn-results");
  await p.keyboard.press("Escape");
  await nav("settings");
  await shot("settings");
  await p.locator("main").evaluate((el) => (el.scrollTop = el.scrollHeight));
  await shot("advanced");
  if (mac) {
    await click(".row .bad");
    await shot("remove");
    await p.keyboard.press("Escape");
  }
  await nav("diagnostics");
  await shot("diagnostics");
  if (mac) {
    await click(".panel .row button");
    await shot("repair");
    await p.keyboard.press("Escape");
  }
  await nav("updates");
  await click(".row button");
  await ready();
  await shot("updates");
  await nav("logs");
  await ready();
  await p.locator(".log").first().waitFor();
  await shot("logs");
  await p.close();
}
try {
  for (const [w, h] of [
    [900, 600],
    [1100, 720],
  ])
    for (const platform of ["macos", "windows"])
      await Promise.all(
        ["dark", "light"].flatMap((theme) =>
          ["ru", "en"].map((lang) => review(w, h, theme, lang, platform)),
        ),
      );
  await writeFile("screenshots/files.txt", files.sort().join("\n") + "\n");
  console.log(files.length, errors);
  if (errors.length) process.exitCode = 1;
} finally {
  await browser.close();
}
