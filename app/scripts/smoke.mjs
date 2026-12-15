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
  assert.match(await p.locator("main").innerText(), /YouTube WebSocket/);
  assert.equal(await p.locator(".row .bad").count(), 0);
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
  await p.goto("http://localhost:1420/?platform=macos&firstRun&lang=en");
  await ready();
  await p.locator(".install-note").waitFor();
  assert.match(await p.locator(".hero").innerText(), /ALT ?11/);
  await click("#power");
  assert.equal(await p.locator(".install-note").count(), 0);
  assert.equal(await p.locator(".services .good").count(), 2);
  await click("#power");
  assert.equal(await p.locator(".services .good").count(), 1);
  await nav("strategy");
  assert.equal(await p.locator(".strategyRow").count(), 22);
  assert.doesNotMatch(
    await p.locator("main").innerText(),
    /ALT 1[34]|FAKE TLS AUTO ALT 4/,
  );
  await nav("apps");
  assert.equal(await p.locator(".preset").count(), 34);
  const search = p.getByRole("searchbox");
  await search.fill("FBCDN.net");
  assert.equal(await p.locator(".preset").count(), 2);
  await search.fill("Warframe");
  await click(".preset .toggle");
  assert.doesNotMatch(
    await p.locator("dialog").innerText(),
    /enable the game filter/,
  );
  await p.keyboard.press("Escape");
  await search.fill("T.me");
  await click('[aria-label="Telegram"]');
  await p.getByText(/enable the full IP list/).waitFor();
  await p.keyboard.press("Escape");
  await nav("diagnostics");
  await click(".panel .row button");
  assert.doesNotMatch(await p.locator("dialog").innerText(), /Windows/);
  await click("dialog .primary");
  assert.equal(await p.getByText("Repair", { exact: true }).count(), 0);
  await nav("updates");
  await click(".row button");
  const updates = await p.locator("main").innerText();
  for (const text of ["App version · 1.0.0", "1.1.0", "zapret-for-mac v0.2.0"])
    assert.ok(updates.includes(text));
  await nav("settings");
  assert.doesNotMatch(
    await p.locator("main").innerText(),
    /Windows|UDP fake packets|YouTube WebSocket/,
  );
  await click(".row .bad");
  await p.keyboard.press("Escape");
  await click(".row .bad");
  await click("dialog .bad");
  assert.ok(await p.locator(".row .bad").isDisabled());
  await nav("home");
  await p.locator(".install-note").waitFor();
  console.log("Passed Windows and macOS interaction checks");
} finally {
  await browser.close();
}
