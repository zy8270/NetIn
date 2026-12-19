const { JSDOM } = require('jsdom'),
  assert = require('node:assert/strict'),
  fs = require('fs'),
  cp = require('node:child_process')
const dir = fs.mkdtempSync('/tmp/netin-dom-')
const host = cp.spawn('target/debug/netin', [], {
  env: { ...process.env, NETIN_HOME: dir },
})
const sleep = (t) => new Promise((r) => setTimeout(r, t))
host.stdout.once('data', async (buf) => {
  const url = buf.toString().trim().split(' ').pop()
  const dom = new JSDOM(fs.readFileSync('web/index.html', 'utf8'), {
    runScripts: 'outside-only',
    url,
    pretendToBeVisual: true,
  })
  const w = dom.window
  // Test the actual bundle with built-ins missing on early Nougat WebViews.
  for (const name of [
    'getOwnPropertyDescriptors',
    'fromEntries',
    'entries',
    'values',
    'hasOwn',
  ])
    delete w.Object[name]
  delete w.Array.prototype.flatMap
  delete w.Promise.prototype.finally
  delete w.String.prototype.padStart
  delete w.Element.prototype.replaceChildren
  delete w.queueMicrotask
  delete w.WeakRef
  const $ = (q) => w.document.querySelector(q)
  let cookie = ''
  w.fetch = async (url, opt = {}) => {
    const r = await fetch(new URL(url, w.location.origin), {
      ...opt,
      headers: { ...opt.headers, cookie },
    })
    if (r.headers.has('set-cookie'))
      cookie = r.headers.get('set-cookie').split(';')[0]
    return r
  }
  w.TextEncoder = TextEncoder
  w.TextDecoder = TextDecoder
  w.HTMLCanvasElement.prototype.getContext = () => null
  const wait = async (q) => {
    for (let i = 0; i < 200; i++) {
      if ($(q)) return $(q)
      await sleep(25)
    }
    throw Error(
      'timeout ' + q + ' ' + w.document.body.textContent.trim().slice(0, 240)
    )
  }
  const submit = (sel) =>
    $(sel).dispatchEvent(
      new w.Event('submit', { bubbles: true, cancelable: true })
    )
  try {
    w.eval(fs.readFileSync('web/dist/main.js', 'utf-8'))
    await wait('#sign')
    const icon = $('link[rel="icon"]').href
    assert.equal($('.brand img').src, icon)
    const mark = await w.fetch(icon)
    assert.equal(mark.status, 200)
    assert.equal(mark.headers.get('content-type'), 'image/svg+xml')
    assert.equal(await mark.text(), fs.readFileSync('brand/netin.svg', 'utf8'))
    assert.equal($('#sign').elements.password.minLength, 8)
    $('#sign').elements.user.value = 'devAdmin'
    $('#sign').elements.password.value = $('#sign').elements.again.value =
      require('node:crypto').randomUUID()
    submit('#sign')
    await wait('.hero')
    assert.equal($('aside .brand img').src, icon)
    assert.match($('#endpointList').textContent, /127\.0\.0\.1:17787/)
    console.log('PASS bootstrap and access addresses')
    for (const [h, q] of Object.entries({
      ssh: '#ssh',
      files: '#items',
      browser: '#navigate',
      tunnels: '#tunnels',
      settings: '#prefs',
    })) {
      w.location.hash = h
      await wait(q)
      console.log('PASS', h)
      if (h === 'ssh') {
        $('#termux').click()
        assert.equal($('#ssh').elements.port.value, '8022')
        const fields = $('#ssh').elements
        fields.method.value = 'key'
        fields.method.dispatchEvent(new w.Event('change'))
        assert.equal(fields.privateKey.required, true)
        assert.equal(fields.password.required, false)
        assert.equal($('#keyFields').hidden, false)
        console.log('PASS password and private key selectors')
      }
      if (h === 'browser') {
        assert.equal($('#navigate button').disabled, true)
      }
      if (h === 'tunnels') {
        const f = $('#tunnels').elements
        assert.equal(f.mode.value, 'tcp')
        f.server.value = '203.0.113.9'
        f.remote_port.value = '18443'
        f.frpToken.value = 'fixture'
        f.ngrokDomain.value = 'panel.example.com'
        f.cloudflareToken.value = 'unsaved'
        f.frpToken.dispatchEvent(new w.Event('input', { bubbles: true }))
        assert.match($('#preview').textContent, /203\.0\.113\.9:18443/)
        assert.equal(w.localStorage.length + w.sessionStorage.length, 0)
        console.log('PASS preview without domain and memory-only draft')
      }
    }
    $('#prefs').elements.networks.value = '192.168.77.0/24'
    $('#prefs').elements.vpn.checked = true
    $('#prefs').elements.browser.checked = true
    assert.equal($('#password').elements.password.minLength, 8)
    submit('#prefs')
    await wait('#toast:not([hidden])')
    assert.equal($('#toast').textContent, '设置已保存')
    w.location.hash = 'home'
    await wait('.hero')
    assert.match(w.document.body.textContent, /已开启/)
    w.location.hash = 'tunnels'
    const draft = (await wait('#tunnels')).elements
    assert.equal(draft.frpToken.value, 'fixture')
    assert.equal(draft.server.value, '203.0.113.9')
    assert.equal(draft.remote_port.value, '18443')
    assert.equal(draft.cloudflareToken.value, 'unsaved')
    assert.equal(draft.ngrokDomain.value, 'panel.example.com')
    $('#discard').click()
    for (let n = 0; n < 120 && $('#tunnels')?.elements.frpToken.value; n++)
      await sleep(20)
    assert.equal($('#tunnels').elements.frpToken.value, '')
    console.log('PASS drafts restored on navigation, then discarded')
    w.location.hash = 'browser'
    const nav = await wait('#navigate')
    assert.equal($('#navigate button').disabled, false)
    nav.elements.url.value = '192.168.70.2'
    submit('#navigate')
    assert.match($('#tip').textContent, /192\.168\.70\.2\/32/)
    let calls = 0
    w.WebSocket = class {
      constructor() {
        this.readyState = 0
        calls++
        setTimeout(() => {
          this.readyState = 1
          this.onopen()
        }, 1)
      }
      send(payload) {
        this.sent = JSON.parse(payload)
        w.lastOpen = this.sent
      }
      close() {
        this.onclose?.()
      }
    }
    nav.elements.url.value = '192.168.77.1:8080/home'
    submit('#navigate')
    await sleep(25)
    assert.equal(w.lastOpen.url, 'http://192.168.77.1:8080/home')
    $('#quit').click()
    submit('#navigate')
    await sleep(25)
    assert.equal(calls, 2)
    console.log('PASS address normalization, subnet hint, stop and reconnect')
    $('#out').click()
    await wait('#sign')
    assert(!$('#sign').elements.again)
    console.log('PASS settings saved, logout')
  } catch (err) {
    console.error(err)
    process.exitCode = 1
  } finally {
    w.close()
    host.kill()
    fs.rmSync(dir, { recursive: true, force: true })
  }
})
