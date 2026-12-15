import { chromium } from "playwright";
import assert from "node:assert/strict";
const browser = await chromium.launch();
try {
  const p = await browser.newPage({
    viewport: { width: 900, height: 600 },
    colorScheme: "dark",
  });
  p.setDefaultTimeout(6000);
  const ready = () => p.locator("fieldset:not([disabled])").waitFor();
  const click = async (s) => {
    await p.locator(s).first().click();
    await ready();
  };
  const nav = (name) => click('[data-page="' + name + '"]');
  await p.goto("http://localhost:1420");
  await ready();
  await nav("settings");
  await p.locator("select").first().selectOption("en");
  await ready();
  await p.locator("select").nth(1).selectOption("light");
  await ready();
  assert.equal(await p.locator("html").getAttribute("data-theme"), "light");
  assert.equal(await p.locator("h1").innerText(), "Settings");
  await p.locator('[name="ports"]').first().fill("1000-2000,3000");
  await click("form button");
  await nav("apps");
  await click('[aria-label="WARDOGS"]');
  await click("dialog .primary");
  await nav("settings");
  assert.equal(await p.locator("select").nth(2).inputValue(), "all");
  assert.equal(
    await p.locator('[name="ports"]').first().inputValue(),
    "1000-2000,3000",
  );
  assert.equal(
    await p.locator("[role=switch]").last().getAttribute("aria-checked"),
    "true",
  );
  await nav("diagnostics");
  await click(".panel .row button");
  await click("dialog button.primary");
  await nav("updates");
  await click(".row:last-child button");
  await click(".row:last-child .primary");
  await click("dialog .primary");
  await p.getByText("Up to date").waitFor();
  await nav("strategy");
  await click("#test");
  await click(".test button");
  await p.locator("#test").waitFor();
  await nav("apps");
  await click("#add");
  await p.fill("textarea", "invalid");
  await click("dialog .primary");
  await p.getByText(/Invalid address/).waitFor();
  console.log(
    "Passed language, theme, ports, game, fix, hosts, cancel and invalid input checks",
  );
} finally {
  await browser.close();
}
