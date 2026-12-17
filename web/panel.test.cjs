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
    $('#sign').elements.user.value = 'devAdmin'
    $('#sign').elements.password.value = $('#sign').elements.again.value =
      require('node:crypto').randomUUID()
    submit('#sign')
    await wait('.hero')
    console.log('PASS bootstrap and overview')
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
      }
    }
    $('#prefs').elements.networks.value = '192.168.77.0/24'
    $('#prefs').elements.vpn.checked = true
    submit('#prefs')
    await wait('#toast:not([hidden])')
    assert.equal($('#toast').textContent, '设置已保存')
    w.location.hash = 'home'
    await wait('.hero')
    assert.match(w.document.body.textContent, /已开启/)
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
