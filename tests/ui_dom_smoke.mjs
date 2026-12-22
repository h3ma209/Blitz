// Live headless Chromium DOM smoke test for Blitz UI geometry & hover rules.
// Run: node tests/ui_dom_smoke.mjs (requires Playwright).
import { chromium } from 'playwright';
import assert from 'node:assert/strict';

const html = `<!doctype html>
<html>
<head>
<style>
  html, body { margin: 0; padding: 0; width: 100%; height: 100%; font-family: monospace; }
  .ctx-menu {
    position: fixed;
    width: 200px;
    height: 240px;
    background: #111;
    color: #fff;
    visibility: hidden;
    max-height: calc(100vh - 16px);
    overflow-y: auto;
  }
  .var-hover-host { position: relative; width: 520px; height: 34px; margin: 20px; }
  .var-highlight-mirror {
    position: absolute; inset: 0; padding: 7px 14px; border: 1px solid transparent;
    font: 13px/1.4 monospace; letter-spacing: 0.02em; white-space: pre; box-sizing: border-box;
    pointer-events: none; overflow: hidden;
  }
  .var-highlight-input {
    position: relative; width: 100%; height: 100%; padding: 7px 14px; border: 1px solid transparent;
    font: 13px/1.4 monospace; letter-spacing: 0.02em; box-sizing: border-box;
    background: transparent; color: transparent;
  }
  .tab-strip { display: flex; width: 220px; overflow-x: auto; }
  .tab { display: inline-flex; align-items: center; flex-shrink: 0; white-space: nowrap; padding: 6px 12px; }
</style>
</head>
<body>
  <div id="menu" class="ctx-menu">Menu</div>
  <div class="var-hover-host">
    <div class="var-highlight-mirror">{{endpoint}}/subscribers/<span class="var-token path-var-token" data-var-raw=":subscriberID">:subscriberID</span></div>
    <input id="url" class="var-highlight-input" value="{{endpoint}}/subscribers/:subscriberID" />
  </div>
  <div class="tab-strip">
    <div class="tab">Request One</div>
    <div class="tab">Request Two</div>
    <div class="tab" id="perf-tab">Performance</div>
  </div>
</body>
</html>`;

function placeMenu(id, x, y) {
  const el = document.getElementById(id);
  const zoom = parseFloat(getComputedStyle(document.documentElement).zoom) || 1;
  const vw = document.documentElement.clientWidth || window.innerWidth;
  const vh = document.documentElement.clientHeight || window.innerHeight;
  const margin = 8;
  el.style.maxHeight = Math.max(120, Math.floor((vh - margin * 2) / zoom)) + 'px';
  const rect = el.getBoundingClientRect();
  let targetX = x;
  let targetY = y;
  if (targetX + rect.width + margin > vw) targetX = Math.max(margin, vw - rect.width - margin);
  else targetX = Math.max(margin, targetX);
  if (targetY + rect.height + margin > vh) {
    const flipped = targetY - rect.height;
    targetY = flipped >= margin ? flipped : Math.max(margin, vh - rect.height - margin);
  } else targetY = Math.max(margin, targetY);
  el.style.left = (targetX / zoom) + 'px';
  el.style.top = (targetY / zoom) + 'px';
  const after = el.getBoundingClientRect();
  const dx = targetX - after.left;
  const dy = targetY - after.top;
  if (Math.abs(dx) > 0.5 || Math.abs(dy) > 0.5) {
    el.style.left = (parseFloat(el.style.left) + dx / zoom) + 'px';
    el.style.top = (parseFloat(el.style.top) + dy / zoom) + 'px';
  }
  el.style.visibility = 'visible';
  return { rect: el.getBoundingClientRect(), vw, vh };
}

const browser = await chromium.launch({ headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1000, height: 700 } });
  await page.setContent(html);

  // 1. Zoom = 1.25, right-click near bottom edge -> flips up & stays in viewport
  await page.evaluate(() => { document.documentElement.style.zoom = '1.25'; });
  const bottom = await page.evaluate(placeMenu, 'menu', 120, 680);
  // 2. Right-click near right edge at zoom = 1.0 -> clamps left
  await page.evaluate(() => { document.documentElement.style.zoom = '1.0'; });
  const right = await page.evaluate(([fn, id, x, y]) => {
    const f = new Function('id', 'x', 'y', fn);
    return f(id, x, y);
  }, [`return (${placeMenu.toString()})(id, x, y);`, 'menu', 980, 100]);

  assert.ok(bottom.rect.bottom <= bottom.vh - 7, `bottom clipped: ${JSON.stringify(bottom)}`);
  assert.ok(bottom.rect.top >= 7, `top clipped: ${JSON.stringify(bottom)}`);
  assert.ok(right.rect.right <= right.vw - 7, `right clipped: ${JSON.stringify(right)}`);

  // 3. Exact token hit-test on :subscriberID
  const hit = await page.evaluate(() => {
    const tok = document.querySelector('.path-var-token');
    const r = tok.getBoundingClientRect();
    return { raw: tok.getAttribute('data-var-raw'), left: r.left, right: r.right, width: r.width };
  });
  assert.equal(hit.raw, ':subscriberID');
  assert.ok(hit.width > 40, `token rect collapsed: ${JSON.stringify(hit)}`);

  // 4. Tab does not shrink inside narrow scrollable tab strip
  const perfTab = await page.evaluate(() => {
    const el = document.getElementById('perf-tab');
    const cs = getComputedStyle(el);
    return { flexShrink: cs.flexShrink, whiteSpace: cs.whiteSpace, w: el.getBoundingClientRect().width };
  });
  assert.equal(perfTab.flexShrink, '0');
  assert.equal(perfTab.whiteSpace, 'nowrap');
  assert.ok(perfTab.w > 60);

  console.log('UI DOM smoke checks passed:', { bottom: bottom.rect, right: right.rect, hit, perfTab });
} finally {
  await browser.close();
}
