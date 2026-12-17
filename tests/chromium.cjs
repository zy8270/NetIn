// Optional mobile viewport smoke test. The Android renderer is represented by a local WebSocket peer.
const { chromium } = require('playwright-core'),
  WS = require('ws')
const crypto = require('crypto'),
  fs = require('fs'),
  cp = require('child_process'),
  readline = require('readline'),
  assert = require('assert/strict')
const root = 'http://127.0.0.1:17787'
const delay = (ms) => new Promise((r) => setTimeout(r, ms))
async function go() {
  const tmp = fs.mkdtempSync(
      require('path').join(require('os').tmpdir(), 'netin-screen-')
    ),
    salt = crypto.randomBytes(32).toString('hex'),
    device = crypto.randomBytes(32).toString('hex')
  cp.execFileSync('javac', ['-d', tmp, 'tests/jni/io/netin/host/Native.java'])
  const child = cp.spawn('java', ['-cp', tmp, 'io.netin.host.Native', tmp])
  const lines = readline
    .createInterface({ input: child.stdout })
    [Symbol.asyncIterator]()
  let browser,
    hand,
    errors = []
  try {
    child.stdin.write(salt + '\n' + device + '\nstart\n')
    assert.equal((await lines.next()).value, 'true')
    browser = await chromium.launch({
      headless: true,
      args: ['--no-proxy-server', '--disable-background-networking'],
    })
    const p = await browser.newPage({
      viewport: { width: 360, height: 740 },
      userAgent: 'Mozilla/5.0 (Linux; Android 7.0; wv) Chrome/51.0 NetInHost/1',
    })
    // Exercise the old WebView code paths even with current Chromium.
    await p.addInitScript(() => {
      delete window.queueMicrotask
      delete Object.getOwnPropertyDescriptors
      delete Object.fromEntries
      delete Object.entries
      delete Object.values
      delete Object.hasOwn
      delete String.prototype.padStart
      delete Array.prototype.flatMap
      delete window.ResizeObserver
      delete Element.prototype.replaceChildren
    })
    p.on('pageerror', (e) => errors.push(e.message))
    p.on('console', (e) => {
      if (e.type() === 'error' && !e.text().includes('401'))
        errors.push(e.text().slice(0, 160))
    })
    p.setDefaultTimeout(35000)
    await p.goto('http://127.0.0.1:17790/')
    await p.waitForSelector('.entry')
    assert.equal(p.url(), root + '/')
    await p.goto(root + '#setup=' + salt)
    await p.reload()
    await p.fill('[name="user"]', 'LocalTest')
    const passwd = crypto.randomBytes(4).toString('hex')
    await p.fill('[name="password"]', passwd)
    await p.fill('[name="again"]', passwd)
    await p.click('#sign button')
    await p.waitForSelector('#endpointList')
    console.log(
      'PASS Chromium local redirect, login, 8-character password and access list'
    )
    for (const [tab, el] of Object.entries({
      home: '#endpointList',
      ssh: '#ssh',
      files: '#items',
      tunnels: '#tunnels',
      settings: '#prefs',
    })) {
      await p.locator('nav a[href="#' + tab + '"]').click()
      await p.waitForSelector(el)
      if (tab === 'ssh') await p.selectOption('[name="method"]', 'key')
      if (tab === 'tunnels') {
        await p.fill('[name="server"]', '203.0.113.1')
        await p.fill('[name="remote_port"]', '18443')
        await p.fill('[name="frpToken"]', 'only-in-memory')
      }
      assert.equal(
        await p.evaluate(
          () => document.documentElement.scrollWidth - innerWidth
        ),
        0,
        tab + ' overflowing on mobile'
      )
    }
    await p.fill('[name="networks"]', '192.168.81.0/24')
    await p.locator('label.switch').first().click()
    await p.click('#prefs button')
    await p.waitForSelector('#toast:not([hidden])')
    await p.locator('nav a[href="#tunnels"]').click()
    await p.waitForSelector('#tunnels')
    assert.equal(await p.inputValue('[name="frpToken"]'), 'only-in-memory')
    console.log('PASS Chromium mobile widths and draft after navigation')
    await p.locator('nav a[href="#browser"]').click()
    await p.fill('#navigate input', '192.168.81.10:8081')
    await p.click('#navigate button')
    await delay(300)
    hand = new WS(root.replace('http', 'ws') + '/device', {
      headers: { 'X-Device': device },
    })
    const received = await Promise.race([
      new Promise((res, rej) => {
        hand.once('message', (data) => res(JSON.parse(data.toString())))
        hand.on('error', rej)
      }),
      delay(15000).then(() => null),
    ])
    if (!received)
      throw Error('No browser open message: ' + (await p.textContent('#tip')))
    assert.equal(received.url, 'http://192.168.81.10:8081/')
    const jpeg = await p.screenshot({ type: 'jpeg' })
    hand.send(jpeg)
    await p.waitForFunction(
      () => document.getElementById('view').naturalWidth > 0
    )
    const tap = new Promise((res, rej) => {
      hand.once('message', (data) => res(JSON.parse(data.toString())))
      hand.once('error', rej)
    })
    await p.locator('#view').click()
    const point = await Promise.race([tap, delay(6000).then(() => null)])
    assert.equal(point?.op, 'tap')
    assert.ok(Math.abs(point.x - 0.5) < 0.03 && Math.abs(point.y - 0.5) < 0.03)
    console.log(
      'PASS Chromium browser WS upgrade, lazy device attach, address selection, JPEG, tap'
    )
    await p.click('#quit')
    await p.waitForFunction(() => document.getElementById('view').hidden)
    assert.deepEqual(errors, [])
  } finally {
    if (errors.length) console.log(errors)
    hand?.terminate()
    await browser?.close()
    child.kill()
    fs.rmSync(tmp, { recursive: true, force: true })
  }
}
go()
  .then(() => process.exit(0))
  .catch((e) => {
    console.error(e)
    process.exit(1)
  })
