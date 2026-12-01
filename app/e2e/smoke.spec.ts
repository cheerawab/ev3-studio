// Headless smoke test of the browser build (stage B): example fishing -> text and back ->
// compile -> simulate 2 s -> LCD not blank -> start the game -> drag motor B -> hook line moves.
import { test, expect, type Page } from '@playwright/test';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';

type W = Window & {
  __ev3perf: Record<string, number>;
  __ev3sim?: unknown;
  __ev3test: { source(): string; blocksText(): string | null; mode(): string; format(s: string): string | null };
};

/** Number of dark LCD pixels in column x between y0 and y1 (LCD coordinates). */
async function lcdColumn(page: Page, x: number, y0: number, y1: number): Promise<number> {
  return page.evaluate(
    ([x, y0, y1]) => {
      const c = document.querySelector('[data-testid="lcd"]') as HTMLCanvasElement;
      const ctx = c.getContext('2d')!;
      const s = c.width / 178;
      const img = ctx.getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let y = y0; y <= y1; y++) {
        const px = Math.floor(x * s + s / 2);
        const py = Math.floor(y * s + s / 2);
        const i = (py * c.width + px) * 4;
        if (img[i] + img[i + 1] + img[i + 2] < 3 * 110) n++;
      }
      return n;
    },
    [x, y0, y1],
  );
}

/** Dark pixels on the whole LCD. */
async function lcdDark(page: Page): Promise<number> {
  return page.evaluate(() => {
    const c = document.querySelector('[data-testid="lcd"]') as HTMLCanvasElement;
    const ctx = c.getContext('2d')!;
    const s = c.width / 178;
    const img = ctx.getImageData(0, 0, c.width, c.height).data;
    let n = 0;
    for (let y = 0; y < 128; y++)
      for (let x = 0; x < 178; x++) {
        const i = (Math.floor(y * s + s / 2) * c.width + Math.floor(x * s + s / 2)) * 4;
        if (img[i] + img[i + 1] + img[i + 2] < 3 * 110) n++;
      }
    return n;
  });
}

async function press(page: Page, testId: string, ms = 150): Promise<void> {
  const b = (await page.getByTestId(testId).boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(ms);
  await page.mouse.up();
}

/** Drags a dial around its centre by `degrees` (positive = clockwise on screen). */
async function turnDial(page: Page, testId: string, degrees: number): Promise<void> {
  const b = (await page.getByTestId(testId).boundingBox())!;
  const cx = b.x + b.width / 2;
  const cy = b.y + b.height / 2;
  const r = Math.min(b.width, b.height) * 0.38;
  const at = (a: number) => [cx + r * Math.cos((a * Math.PI) / 180), cy + r * Math.sin((a * Math.PI) / 180)] as const;
  let [x, y] = at(-90);
  await page.mouse.move(x, y);
  await page.mouse.down();
  const steps = Math.ceil(Math.abs(degrees) / 6);
  for (let i = 1; i <= steps; i++) {
    [x, y] = at(-90 + (degrees * i) / steps);
    await page.mouse.move(x, y);
    await page.waitForTimeout(8);
  }
  await page.waitForTimeout(150);
  await page.mouse.up();
}

test('fishing: blocks <-> text, compile, simulate, motor dial moves the hook', async ({ page }) => {
  const perf: Record<string, unknown> = {};
  // force the download fallback for "Compile .rbf" (no native save picker in headless tests)
  await page.addInitScript(() => {
    (window as unknown as Record<string, unknown>).showSaveFilePicker = undefined;
    localStorage.clear();
  });
  const t0 = Date.now();
  await page.goto('/');
  await expect(page.getByTestId('tb-run')).toBeVisible();
  await page.waitForFunction(() => (window as unknown as W).__ev3perf?.startMs > 0);
  perf.loadWallMs = Date.now() - t0;
  perf.startMs = await page.evaluate(() => (window as unknown as W).__ev3perf.startMs);

  // open the example with one click (after opening the gallery)
  // NOTE: the Examples gallery was removed from the app; this step needs a new way to load fishing.ev3s.
  await page.getByTestId('tb-examples').click();
  await page.getByTestId('example-fishing').click();
  await expect(page.locator('[data-testid="blocks-pane"] .blocklyBlockCanvas .blocklyDraggable').first()).toBeVisible();
  perf.openMs = await page.evaluate(() => (window as unknown as W).__ev3perf.openMs);
  const blockCount = await page.locator('[data-testid="blocks-pane"] .blocklyBlockCanvas .blocklyDraggable').count();
  perf.blocksRendered = blockCount;
  expect(blockCount).toBeGreaterThan(100);

  // blocks -> text -> blocks: the text is the example, and the blocks convert back to it
  const source = await page.evaluate(() => (window as unknown as W).__ev3test.source());
  expect(source).toContain('FISH DUEL');
  await page.getByTestId('mode-text').click();
  await expect(page.locator('.cm-content')).toContainText('var fx = -12');
  perf.toTextMs = await page.evaluate(() => (window as unknown as W).__ev3perf.switchMs);
  // a text edit makes the blocks stale: switching back rebuilds them from the text
  await page.locator('.cm-content').click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.type('# smoke test\n');
  await page.waitForTimeout(300);
  await page.getByTestId('mode-blocks').click();
  await expect(page.getByTestId('mode-blocks')).toHaveAttribute('aria-selected', 'true');
  perf.toBlocksMs = await page.evaluate(() => (window as unknown as W).__ev3perf.switchMs);
  const edited = await page.evaluate(() => (window as unknown as W).__ev3test.source());
  expect(edited).toContain('# smoke test');
  // the blocks hold exactly the program of the edited text (in canonical form)
  const fromBlocks = await page.evaluate(() => (window as unknown as W).__ev3test.blocksText());
  const canonical = await page.evaluate((s) => (window as unknown as W).__ev3test.format(s), edited);
  expect(fromBlocks).toBe(canonical);
  // undo the text edit (unified history) -> the example again
  await page.getByTestId('tb-undo').click();
  await expect.poll(() => page.evaluate(() => (window as unknown as W).__ev3test.source())).toBe(source);
  await page.getByTestId('mode-split').click();
  await expect(page.locator('[data-testid="text-pane"] .cm-content')).toBeVisible();
  await expect(page.locator('[data-testid="blocks-pane"] .blocklyMainBackground')).toBeVisible();
  await page.getByTestId('mode-blocks').click();
  await expect(page.getByTestId('diagnostics')).toContainText(/沒有問題|No problems/);

  // compile .rbf (browser: download)
  const download = page.waitForEvent('download');
  await page.getByTestId('tb-compile').click();
  const d = await download;
  expect(d.suggestedFilename()).toBe('fishing.rbf');
  perf.compileMs = await page.evaluate(() => (window as unknown as W).__ev3perf.compileMs);

  // simulate 2 s: the title screen is on the LCD
  await page.getByTestId('tb-run').click();
  await expect(page.getByTestId('tb-stop')).toBeVisible();
  await page.waitForTimeout(2000);
  const dark = await lcdDark(page);
  perf.titleDarkPixels = dark;
  expect(dark).toBeGreaterThan(100);

  // CENTER starts the game; P1's line hangs at x = 44 from the water (y 22) down 22 + d1
  await press(page, 'btn-enter');
  await page.waitForTimeout(600);
  const before = await lcdColumn(page, 44, 24, 127);
  await turnDial(page, 'motor-dial-B', 180);
  await page.waitForTimeout(500);
  const after = await lcdColumn(page, 44, 24, 127);
  perf.hookBefore = before;
  perf.hookAfter = after;
  expect(after).toBeGreaterThan(before + 15);

  // let it run a little and read the simulator statistics
  await page.waitForTimeout(2000);
  perf.sim = await page.evaluate(() => {
    const s = (window as unknown as W).__ev3sim as { stats?: unknown } | undefined;
    return s && typeof s === 'object' && 'stats' in s ? JSON.parse(JSON.stringify(s.stats)) : null;
  });
  await page.getByTestId('tb-stop').click();
  await expect(page.getByTestId('tb-run')).toBeVisible();

  mkdirSync('test-results', { recursive: true });
  writeFileSync('test-results/perf.json', JSON.stringify(perf, null, 2));
  console.log('PERF', JSON.stringify(perf));
});

test('build a program with blocks: drag, new variable, undo/redo, text view', async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.clear();
    (window as unknown as Record<string, unknown>).showSaveFilePicker = undefined;
  });
  await page.goto('/');
  await page.waitForFunction(() => (window as unknown as W).__ev3perf?.startMs > 0);
  const source = () => page.evaluate(() => (window as unknown as W).__ev3test.source());
  expect(await source()).toBe('');

  // drag "wait 1 seconds" from the Control flyout under the start hat
  const hat = (await page.locator('[data-testid="blocks-pane"] .blocklyBlockCanvas > .blocklyDraggable').first().boundingBox())!;
  await page.locator('.blocklyToolboxCategory', { hasText: '控制' }).first().click();
  const wait = (await page.locator('.blocklyFlyout .blocklyDraggable', { hasText: '等待' }).first().boundingBox())!;
  await page.mouse.move(wait.x + 8, wait.y + 8);
  await page.mouse.down();
  await page.mouse.move(wait.x + 60, wait.y + 20, { steps: 5 });
  await page.mouse.move(hat.x + 8, hat.y + hat.height + 6, { steps: 10 });
  await page.mouse.up();
  await expect.poll(source).toBe('wait 1\n');

  // make a number variable with the flyout button and the in-app dialog
  await page.locator('.blocklyToolboxCategory', { hasText: '變數' }).first().click();
  await page.locator('.blocklyFlyoutButton', { hasText: '建立數字變數' }).click();
  await page.getByTestId('dialog-input').fill('score');
  await page.getByTestId('dialog-ok').click();
  await expect.poll(source).toBe('var score = 0\n\nwait 1\n');

  // one history for blocks and text
  await page.getByTestId('tb-undo').click();
  await expect.poll(source).toBe('wait 1\n');
  await page.getByTestId('tb-redo').click();
  await expect.poll(source).toBe('var score = 0\n\nwait 1\n');

  // the text view shows the same program; the toolbox switches language
  await page.getByTestId('mode-text').click();
  await expect(page.locator('.cm-content')).toContainText('var score = 0');
  await page.getByTestId('mode-blocks').click();
  await page.getByTestId('tb-settings').click();
  await page.getByText('English').click();
  await page.keyboard.press('Escape');
  await expect(page.locator('.blocklyToolboxCategory', { hasText: 'Motors' })).toBeVisible();
  await expect(page.locator('[data-testid="blocks-pane"] .blocklyText', { hasText: 'when program starts' })).toBeVisible();
  expect(await source()).toBe('var score = 0\n\nwait 1\n');

  // brick buttons need the desktop app in the browser
  await page.getByTestId('tb-connect').click();
  await expect(page.getByTestId('toast')).toContainText(/desktop app/);

  // save (browser: download) gives the canonical text
  const saved = page.waitForEvent('download');
  await page.getByTestId('tb-save').click();
  const sd = await saved;
  expect(sd.suggestedFilename()).toMatch(/\.ev3s$/);
  expect(readFileSync(await sd.path(), 'utf8')).toBe('var score = 0\n\nwait 1\n');

  // export .ev3 for EV3 Lab, then open it again (import)
  const exported = page.waitForEvent('download');
  await page.getByTestId('tb-export').click();
  const ed = await exported;
  expect(ed.suggestedFilename()).toMatch(/\.ev3$/);
  const ev3Path = test.info().outputPath('export.ev3');
  await ed.saveAs(ev3Path);
  const chooser = page.waitForEvent('filechooser');
  await page.getByTestId('tb-open').click();
  await (await chooser).setFiles(ev3Path);
  await expect.poll(source).toContain('wait 1');
  expect(await source()).toContain('var score = 0');
});
