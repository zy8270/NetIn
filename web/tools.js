import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import {
  $,
  api,
  esc,
  icon,
  bind,
  notify,
  field,
  toggle,
  submit,
  ask,
  modal,
  native,
  socket,
} from './ui.js'

export function terminal(el, s, save) {
  const favorites = s.options.favorites
  let term,
    ws,
    resize,
    session = 0
  const stop = () => {
    ++session
    ws?.close()
    resize?.disconnect()
    term?.dispose()
    term = ws = resize = null
  }
  el.innerHTML = `<section id="sshbox" class="card"><div class="heading"><h3>SSH 连接</h3><button id="termux">${icon('SquareTerminal')}Termux</button></div>
 <div id="tmhelp" hidden><p>打开 Termux，依次运行以下命令。将最后一行输出填入用户名，密码使用 passwd 设置的值。</p><pre>pkg install openssh
passwd
sshd -o ListenAddress=127.0.0.1 -p 8022
whoami</pre>${native() ? '<a href="netin://termux">打开 Termux</a>' : ''}</div>
 <form id="ssh"><div class="grid">${field('主机 IPv4', 'host', '', 'text', 'required inputmode="decimal" placeholder="192.168.1.10"')}${field('端口', 'port', 22, 'number', 'required min="1" max="65535"')}${field('用户名', 'user', '', 'text', 'required autocomplete="off"')}<label>认证方式<select name="method"><option value="password">密码登录</option><option value="key">SSH 私钥</option></select></label></div>
 <div id="passwordFields">${field('密码', 'password', '', 'password', 'required autocomplete="off"')}</div>
 <div id="keyFields" hidden>
 <label>选择私钥文件（最多 32 KiB）<input type="file" id="keyfile"></label>
 <label>或粘贴 OpenSSH / PEM 私钥<textarea name="privateKey" rows="4" autocomplete="off" spellcheck="false" placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"></textarea></label>
 ${field('私钥口令（未加密时留空）', 'phrase', '', 'password', 'autocomplete="off"')}
 <p>私钥会通过当前面板连接交给安卓主机，仅用于本次认证。请只在可信主机和已核实的 HTTPS 入口使用。</p></div>
 <div class="row wrap">${submit('连接', 'Terminal')}${toggle('remember', '记住主机和用户名', true)}</div>
 <p>首次连接需要核对主机指纹，密码、私钥和口令均不会保存在常用连接中。</p></form></section>
 <div id="termArea" hidden><div class="row heading"><strong id="peer"></strong><button id="end">断开</button></div>
 <div id="screen"></div><div id="keys" class="row"></div></div>
 <section id="saved" class="card listing"></section>`
  const f = $('#ssh'),
    inputs = f.elements
  function clearSecrets() {
    inputs.password.value =
      inputs.privateKey.value =
      inputs.phrase.value =
      $('#keyfile').value =
        ''
  }
  inputs.method.onchange = () => {
    const key = inputs.method.value === 'key'
    clearSecrets()
    $('#passwordFields').hidden = key
    $('#keyFields').hidden = !key
    inputs.password.required = !key
    inputs.privateKey.required = key
  }
  bind(
    '#keyfile',
    (_, picker) => {
      const file = picker.files[0]
      inputs.privateKey.value = ''
      if (!file) return
      if (file.size > 32768) {
        picker.value = ''
        throw Error('私钥文件不能超过 32 KiB')
      }
      const reader = new FileReader()
      reader.onload = () => {
        if (picker.files[0] === file) inputs.privateKey.value = reader.result
      }
      reader.onerror = () => notify('无法读取私钥文件')
      reader.readAsText(file)
    },
    'change'
  )
  function fill(x) {
    clearSecrets()
    inputs.host.value = x.host
    inputs.port.value = x.port
    inputs.user.value = x.user
    inputs.password.value = ''
    if (x.host === '127.0.0.1' && x.port === 8022) $('#tmhelp').hidden = false
    if (!x.user) inputs.user.focus()
    else if (inputs.method.value === 'key') inputs.privateKey.focus()
    else inputs.password.focus()
  }
  bind('#termux', () => fill({ host: '127.0.0.1', port: 8022, user: '' }))
  const draw = () => {
    $('#saved').innerHTML =
      `<h3>常用连接</h3>${favorites.length ? '' : '<p>成功连接后，主机和已核对的指纹会显示在这里。</p>'}` +
      favorites
        .map(
          (x, i) =>
            `<div class="line"><button id="fav${i}" class="flat grow"><span>${esc(x.name)}<small>${esc(x.user)}@${esc(x.host)}:${x.port}</small></span></button><button aria-label="移除" class="iconbtn" id="remove${i}">${icon('Trash2')}</button></div>`
        )
        .join('')
    favorites.forEach((v, i) => {
      bind('#fav' + i, () => fill(v))
      bind('#remove' + i, async () => {
        if (await ask('移除常用连接', v.name, '移除')) {
          favorites.splice(i, 1)
          await save({ favorites }, false)
          draw()
        }
      })
    })
  }
  draw()
  function reset() {
    stop()
    $('#termArea').hidden = true
    $('#sshbox').hidden = false
    $('#saved').hidden = false
    f.querySelector('button[type=submit]').disabled = false
  }
  bind('#end', reset)
  bind(
    '#ssh',
    async () => {
      const data = Object.fromEntries(new FormData(f))
      const host = data.host.trim(),
        port = Number(data.port),
        user = data.user.trim()
      if (
        !/^(\d{1,3}\.){3}\d{1,3}$/.test(host) ||
        host.split('.').some((n) => +n > 255)
      )
        throw Error('请输入 IPv4 地址')
      const fav = favorites.find((v) => v.host === host && v.port === port)
      const keyAuth = data.method === 'key'
      if (
        keyAuth &&
        (!data.privateKey.trim() || data.privateKey.length > 32768)
      )
        throw Error('请提供有效的 SSH 私钥')
      let credentials = keyAuth
        ? JSON.stringify({
            private_key: data.privateKey,
            passphrase: data.phrase,
          })
        : data.password
      clearSecrets()
      delete data.password
      delete data.privateKey
      delete data.phrase
      f.querySelector('button[type=submit]').disabled = true
      const dial = (fingerprint) => {
        const id = ++session
        const conn = socket('ssh')
        ws = conn
        conn.binaryType = 'arraybuffer'
        conn.onopen = () =>
          conn.send(
            JSON.stringify({
              host,
              port,
              user,
              fingerprint,
              key_auth: keyAuth,
              cols: 90,
              rows: 30,
            })
          )
        conn.onmessage = async (e) => {
          if (id !== session) return
          if (typeof e.data !== 'string') {
            term?.write(new Uint8Array(e.data))
            return
          }
          const msg = JSON.parse(e.data)
          if (msg.error) {
            notify(msg.error)
            reset()
            return
          }
          if (msg.fingerprint) {
            conn.onclose = null
            conn.close()
            if (
              await ask(
                '核对 SSH 主机指纹',
                host +
                  ':' +
                  port +
                  '\n' +
                  msg.fingerprint +
                  '\n请与主机提供的 SHA-256 指纹比对。',
                '指纹一致，继续'
              )
            ) {
              if (id === session) dial(msg.fingerprint)
            } else if (id === session) reset()
            return
          }
          if (msg.password || msg.key) {
            if (Boolean(msg.key) !== keyAuth) {
              notify('SSH 认证方式不匹配')
              reset()
              return
            }
            conn.send(credentials)
            credentials = ''
            return
          }
          if (msg.ready) {
            $('#termArea').hidden = false
            $('#sshbox').hidden = true
            $('#saved').hidden = true
            $('#peer').textContent = user + '@' + host + ':' + port
            term = new Terminal({
              cursorBlink: true,
              fontFamily: 'Consolas, monospace',
              fontSize: 14,
              scrollback: 2500,
              theme: {
                background: '#102329',
                foreground: '#e1fff5',
                cursor: '#84e0bd',
              },
            })
            const fit = new FitAddon()
            term.loadAddon(fit)
            term.open($('#screen'))
            let ctrl = false
            const send = (t) => {
              if (conn.readyState === 1) conn.send(new TextEncoder().encode(t))
            }
            term.onData((t) => {
              if (ctrl && /^[a-z]$/i.test(t))
                t = String.fromCharCode(t.toUpperCase().charCodeAt(0) - 64)
              ctrl = false
              $('#ctrl')?.classList.remove('on')
              send(t)
            })
            term.onResize(({ cols, rows }) => {
              if (conn.readyState === 1) conn.send(JSON.stringify([cols, rows]))
            })
            resize = new ResizeObserver(() => {
              if (id === session) fit.fit()
            })
            resize.observe($('#screen'))
            fit.fit()
            term.focus()
            $('#keys').replaceChildren()
            for (const [label, key] of Object.entries({
              Esc: '\x1b',
              Tab: '\t',
              Ctrl: '',
              '↑': '\x1b[A',
              '↓': '\x1b[B',
              '←': '\x1b[D',
              '→': '\x1b[C',
              'Ctrl+C': '\x03',
              '/': '/',
              '-': '-',
            })) {
              const b = document.createElement('button')
              b.textContent = label
              if (!key) b.id = 'ctrl'
              b.onpointerdown = (e) => e.preventDefault()
              b.onclick = () => {
                if (!key) {
                  ctrl = !ctrl
                  b.classList.toggle('on', ctrl)
                } else send(key)
                term?.focus()
              }
              $('#keys').append(b)
            }
            if (
              data.remember &&
              !favorites.some(
                (x) => x.user === user && x.host === host && x.port === port
              )
            ) {
              favorites.unshift({
                name: host === '127.0.0.1' ? 'Termux' : host,
                host,
                port,
                user,
                fingerprint,
              })
              await save({ favorites }, false)
              draw()
            }
          }
        }
        conn.onclose = () => {
          if (id !== session) return
          credentials = ''
          if (term) term.writeln('\r\n[连接已结束]')
          else {
            notify('连接已关闭，请检查网络与登录状态')
            reset()
          }
        }
      }
      dial(fav?.fingerprint || '')
    },
    'submit'
  )
  return stop
}
function size(v) {
  let n = Number(v),
    i = 0
  while (n >= 1024 && i < 4) {
    n /= 1024
    i++
  }
  return (i ? n.toFixed(1) : n) + ' ' + ['B', 'KiB', 'MiB', 'GiB', 'TiB'][i]
}
export function files(el, s) {
  let path = '',
    tree = false,
    storage = Boolean(s.device?.storage),
    rev = 0
  el.innerHTML = `<section class="card"><div class="row wrap">
 <select id="storage" aria-label="文件来源"><option value="false">应用共享目录</option><option value="true">安卓授权文件夹</option><option value="storage" ${storage ? 'selected' : ''}>手机存储${storage ? '' : '（未授权）'}</option></select>
 <button id="mkdir">${icon('Plus')}新建</button>
 <button id="upload" class="primary">${icon('Upload')}上传</button><input hidden type="file" id="pick" multiple>
 </div>
 ${native() ? `<p><a href="netin://storage">${storage ? '管理所有文件权限' : '授权访问所有文件'}</a>　<a href="netin://folder">选择共享文件夹</a>　<a href="netin://revoke">撤销文件夹授权</a></p><small>授权后，登录面板可读写手机共享存储。系统目录和其他应用的私有数据不可用。</small>` : ''}
 <div class="line"><button id="up" class="iconbtn" aria-label="上一级">${icon('ArrowLeft')}</button><strong id="path" class="grow wrap"></strong><button id="refresh" class="iconbtn" title="刷新">${icon('RefreshCw')}</button></div>
 <div id="items"></div></section>`
  const query = (p) =>
    'tree=' + tree + '&storage=' + storage + '&path=' + encodeURIComponent(p)
  const join = (n) => (path ? path + '/' + n : n)
  const nameOK = (n) => {
    if (
      !n?.trim() ||
      n.includes('/') ||
      n.includes('\\') ||
      n === '..' ||
      n === '.'
    )
      throw Error('请输入有效名称')
    return n
  }
  const change = async (op, p, to = '') => {
    await api('files', { tree, storage, op, path: p, to })
    await load()
  }
  const load = async () => {
    const id = ++rev
    const box = $('#items')
    $('#path').textContent = '/' + path
    $('#up').disabled = !path
    box.innerHTML = '<p>读取中…</p>'
    try {
      const { items } = await api('files?' + query(path))
      if (id !== rev) return
      items.sort(
        (a, b) =>
          Number(b.dir) - Number(a.dir) ||
          a.name.localeCompare(b.name, 'zh-CN', { numeric: true })
      )
      box.innerHTML =
        items
          .map((item, i) => {
            const sym = item.dir
              ? 'Folder'
              : item.mime.startsWith('video/')
                ? 'FileVideo'
                : item.mime.startsWith('image/')
                  ? 'Image'
                  : 'File'
            return `<div class="line"><button class="flat grow" id="open${i}">${icon(sym, 22)}<span class="filename">${esc(item.name)}<small>${item.dir ? '文件夹' : size(item.size)}</small></span></button>
 ${item.dir ? '' : `<a class="iconbtn" aria-label="下载" href="/api/download?${esc(query(join(item.name)))}" download="${esc(item.name)}">${icon('Download')}</a>`}
 <button class="iconbtn" id="ren${i}" aria-label="重命名">${icon('Pencil', 16)}</button><button class="iconbtn danger" id="del${i}" aria-label="删除">${icon('Trash2', 16)}</button></div>`
          })
          .join('') ||
        '<p class="empty">目录为空，可以上传文件或新建文件夹。</p>'
      items.forEach(({ name, dir, mime }, i) => {
        const p = join(name)
        bind('#open' + i, () => {
          if (dir) {
            path = p
            return load()
          }
          const src = '/api/download?' + esc(query(p)),
            tag = mime.startsWith('video/')
              ? 'video'
              : mime.startsWith('audio/')
                ? 'audio'
                : /^image\/(jpeg|png|webp|gif)$/.test(mime)
                  ? 'img'
                  : null
          const m = modal(
            `<h3 class="wrap">${esc(name)}</h3>${tag ? `<${tag} controls playsinline src="${src}"></${tag}>` : '<p>此格式请下载后打开。</p>'}<a href="${src}" download="${esc(name)}">下载文件</a>`
          )
          m.addEventListener('close', () => m.replaceChildren(), { once: true })
        })
        bind('#ren' + i, async () => {
          const next = await ask('重命名', name, '保存', name)
          if (next !== null && next !== name)
            await change('rename', p, join(nameOK(next)))
        })
        bind('#del' + i, async () => {
          if (
            await ask(
              '删除' + (dir ? '空目录' : '文件'),
              p + '\n删除后不能撤销。',
              '确认删除'
            )
          )
            await change('delete', p)
        })
      })
    } catch (e) {
      if (id === rev) box.innerHTML = `<p class="warn">${esc(e.message)}</p>`
    }
  }
  bind('#refresh', load)
  bind('#up', () => {
    path = path.split('/').slice(0, -1).join('/')
    return load()
  })
  bind(
    '#storage',
    (_, n) => {
      tree = n.value === 'true'
      storage = n.value === 'storage'
      path = ''
      return load()
    },
    'change'
  )
  bind('#mkdir', async () => {
    const value = await ask('新建文件夹', '在 /' + path + ' 下创建', '创建', '')
    if (value !== null) await change('mkdir', join(nameOK(value)))
  })
  bind('#upload', () => $('#pick').click())
  bind(
    '#pick',
    async (_, input) => {
      const list = Array.from(input.files),
        start = rev
      for (const file of list) {
        if (start !== rev) break
        notify('正在上传 ' + file.name)
        const r = await fetch('/api/upload?' + query(join(file.name)), {
          method: 'POST',
          credentials: 'same-origin',
          headers: { 'X-NetIn': '1' },
          body: file,
        })
        if (!r.ok) {
          input.value = ''
          throw Error((await r.json()).error || '上传失败')
        }
      }
      input.value = ''
      if (start === rev) {
        notify('上传完成')
        await load()
      }
    },
    'change'
  )
  load()
  return () => {
    rev++
  }
}
export function browser(el, s) {
  let ws,
    last,
    pending,
    timer,
    ended = false,
    message = ''
  const enabled = s.options.browser && s.options.networks.length > 0
  el.innerHTML = `<section class="card"><h3>通过安卓主机打开网页</h3>
 <p>输入内网 IP 或完整网址。打开时主机会自动创建独立网页视图，不需要切换手机界面。一次只支持一个控制端。</p>
 <p>${!s.options.browser ? '远端浏览器未启用' : s.options.networks.length ? '已授权网段　' + esc(s.options.networks.join(' · ')) : '尚未授权目标网段'}　<a href="#settings">修改设置</a></p>
 <form class="row" id="navigate"><input name="url" class="grow" type="text" inputmode="url" autocapitalize="none" spellcheck="false" placeholder="192.168.1.1:8080" required>${submit('打开', 'Globe')}</form>
 <div class="row wrap"><button id="back">后退</button><button id="reload">刷新</button><button id="quit">结束共享</button></div>
 <div id="stage"><p id="tip"></p><img id="view" hidden alt="安卓主机浏览器画面"></div>
 <form class="row" id="input"><input class="grow" name="text" placeholder="点选远端输入框后发送" autocomplete="off"><button>发送</button><button type="button" id="erase">退格</button><button type="button" id="enter">回车</button></form></section>`
  const tip = $('#tip'),
    view = $('#view')
  tip.textContent = enabled
    ? '输入目标地址后点“打开”'
    : '请先在设置中启用浏览器并添加目标网段'
  $('#navigate button').disabled = !enabled
  const send = (op, extra = {}) => {
    if (ws?.readyState === 1) ws.send(JSON.stringify({ op, ...extra }))
  }
  const release = () => {
    clearTimeout(timer)
    if (last) URL.revokeObjectURL(last)
    last = null
    view.removeAttribute('src')
    view.hidden = true
    tip.hidden = false
  }
  const stop = () => {
    ended = true
    ws?.close()
    ws = null
    release()
    tip.textContent = '已结束共享'
  }
  for (const op of ['back', 'reload', 'enter', 'erase'])
    bind('#' + op, () => send(op))
  bind('#quit', stop)
  bind(
    '#input',
    (_, f) => {
      send('text', { value: f.elements.text.value })
      f.reset()
    },
    'submit'
  )
  bind(
    '#navigate',
    (_, f) => {
      if (!enabled) return
      const raw = f.elements.url.value.trim()
      let url
      try {
        url = new URL(/^https?:\/\//i.test(raw) ? raw : 'http://' + raw)
      } catch {
        throw Error('请填写有效的网页地址')
      }
      const number = (addr) =>
        addr.split('.').reduce((n, v) => n * 256 + Number(v), 0)
      if (
        url.username ||
        url.password ||
        !/^(\d{1,3}\.){3}\d{1,3}$/.test(url.hostname)
      )
        throw Error('请使用目标设备的内网 IPv4 地址')
      if (
        !s.options.networks.some((cidr) => {
          const [base, bits] = cidr.split('/'),
            span = 2 ** (32 - Number(bits))
          return (
            Math.floor(number(url.hostname) / span) ===
            Math.floor(number(base) / span)
          )
        })
      ) {
        tip.textContent =
          '目标不在授权网段。请到设置添加 ' +
          url.hostname +
          '/32 或对应的网段。'
        notify(tip.textContent)
        return
      }
      pending = url.href
      message = ''
      ended = false
      release()
      tip.textContent = '正在启动安卓浏览器…'
      timer = setTimeout(() => {
        if (!view.hidden || ended) return
        tip.textContent =
          '暂未收到画面。请检查主机系统 WebView 和目标网络，或重新打开网址。'
      }, 15000)
      if (ws?.readyState === 1) return send('open', { url: pending })
      if (ws?.readyState === 0) return
      const conn = socket('browser')
      ws = conn
      conn.onopen = () => {
        if (conn === ws) send('open', { url: pending })
      }
      conn.onmessage = (e) => {
        if (conn !== ws) return
        clearTimeout(timer)
        if (typeof e.data === 'string') {
          message = e.data
          tip.textContent = message
          notify(message)
          return
        }
        if (last) URL.revokeObjectURL(last)
        view.src = last = URL.createObjectURL(e.data)
        tip.hidden = true
        view.hidden = false
      }
      conn.onclose = () => {
        if (conn !== ws) return
        release()
        ws = null
        tip.textContent =
          message ||
          '连接中断。请重新打开网址，或检查登录状态和入口的 WebSocket 支持。'
      }
    },
    'submit'
  )
  let start
  view.onpointerdown = (e) => {
    start = e.clientY
    view.setPointerCapture(e.pointerId)
  }
  view.onpointerup = (e) => {
    const r = view.getBoundingClientRect(),
      dy = start - e.clientY
    if (Math.abs(dy) > 6) send('scroll', { dy: Math.round(dy * 2) })
    else
      send('tap', {
        x: (e.clientX - r.left) / r.width,
        y: (e.clientY - r.top) / r.height,
      })
  }
  view.onwheel = (e) => {
    e.preventDefault()
    send('scroll', { dy: Math.round(e.deltaY) })
  }
  return stop
}
