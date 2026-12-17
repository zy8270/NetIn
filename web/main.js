import '@xterm/xterm/css/xterm.css'
import './style.css'
import {
  $,
  logo,
  api,
  esc,
  icon,
  bind,
  notify,
  field,
  toggle,
  submit,
  time,
  native,
} from './ui.js'
import { terminal, files, browser } from './tools.js'
const target = $('#app')
let setup = new URLSearchParams(location.hash.slice(1)).get('setup')
if (setup) history.replaceState(null, '', '/')
let state,
  cleanup = () => {},
  timeout,
  loginMode = false,
  seq = 0
const pages = {
  home: ['概览', 'LayoutDashboard'],
  ssh: ['终端', 'Terminal'],
  files: ['文件', 'FolderOpen'],
  browser: ['浏览器', 'Globe'],
  tunnels: ['隧道', 'Network'],
  settings: ['设置', 'Settings'],
}
const providers = [
  ['frp', 'frp', '自托管 frps · HTTPS 反向代理'],
  ['ngrok', 'ngrok', '使用固定 HTTPS 域名'],
  ['cloudflare', 'Cloudflare Tunnel', '控制台指定本机服务地址'],
]
function clear() {
  cleanup()
  cleanup = () => {}
  clearTimeout(timeout)
  const m = $('#modal')
  if (m.open) m.close()
  m.innerHTML = ''
}
async function entry(reason = '') {
  ++seq
  clear()
  state = null
  loginMode = true
  let c
  try {
    c = await api('challenge')
  } catch (e) {
    target.innerHTML = `<div class="loading">${esc(e.message)} <button id="retry">重试</button></div>`
    bind('#retry', () => entry())
    return
  }
  const first = !c.initialized
  target.innerHTML = `<div class="entry"><section class="login">
 ${logo}
 <div class="signal"><span></span>安卓主机 · ${location.protocol === 'https:' ? '安全连接' : '本机面板'}</div>
 <h1>${first ? '设置管理员账号' : '登录内网主机'}</h1>
 <p>${first ? '首次启动，请在主机上创建唯一的管理员账号。' : '使用主机上设置的账号和密码继续。'}</p>
 ${
   first && !setup
     ? '<p class="warn">请从安卓应用或主机终端提供的初始化链接打开。</p>'
     : `<form id="sign">
 ${field('账号', 'user', '', 'text', 'autocomplete="username" required autofocus')}
 ${field('密码', 'password', '', 'password', 'required autocomplete="' + (first ? 'new-password' : 'current-password') + '" ' + (first ? 'minlength="12" placeholder="至少 12 个字符"' : ''))}
 ${first ? field('确认密码', 'again', '', 'password', 'required autocomplete="new-password"') : ''}
 ${c.captcha ? `<div class="row">${field('验证码', 'code', '', 'text', 'required inputmode="numeric" maxlength="5"')}<button class="captcha" id="refresh" type="button" title="更换验证码"><img alt="验证码" src="data:image/png;base64,${esc(c.captcha)}"></button></div>` : ''}
 <div class="warn" role="alert">${esc(reason)}</div>
 ${submit(first ? '创建并进入' : '登录', 'ArrowRight')}</form>`
 }
 </section></div>`
  bind('#refresh', async () => {
    const next = await api('challenge')
    if (next.captcha)
      $('.captcha img').src = 'data:image/png;base64,' + next.captcha
  })
  bind(
    '#sign',
    async (_, f) => {
      const data = Object.fromEntries(new FormData(f))
      if (first && data.again !== data.password)
        throw Error('两次输入的密码不一致')
      f.querySelector('button[type=submit]').disabled = true
      try {
        await api('login', {
          user: data.user,
          password: data.password,
          setup: setup || '',
          code: data.code || '',
        })
        setup = null
        loginMode = false
        await render()
      } catch (e) {
        await entry(e.message)
        if ($('#sign')) $('#sign').elements.user.value = data.user
      }
    },
    'submit'
  )
}
async function render() {
  const id = ++seq
  clear()
  let page = location.hash.slice(1)
  if (!Object.hasOwn(pages, page)) page = 'home'
  try {
    const result = await api('status')
    if (seq !== id) return
    state = result
  } catch (e) {
    if (id === seq) await entry(e.status === 401 ? '' : e.message)
    return
  }
  loginMode = false
  timeout = setTimeout(
    () => entry('会话已到期，请重新登录'),
    Math.max(1000, state.expires * 1000 - Date.now())
  )
  target.innerHTML = `<div class="shell"><aside>${logo}<nav>${Object.entries(
    pages
  )
    .map(
      ([k, [title, sym]]) =>
        `<a href="#${k}" class="${k === page ? 'selected' : ''}">${icon(sym, 20)}${title}</a>`
    )
    .join(
      ''
    )}</nav><div class="sidefoot">NetIn · ${esc(state.version)}<br>Android Host</div></aside>
 <main><header><div><div class="eyebrow">${state.local ? '本机' : '远程'} / ANDROID</div><h1>${page === 'home' ? '主机概览' : pages[page][0]}</h1></div>
 <div class="row"><span class="account">${esc(state.user)}</span><button title="退出登录" class="iconbtn" id="out">${icon('LogOut')}</button></div></header>
 <div id="content"></div></main></div>`
  bind('#out', async () => {
    await api('logout', {})
    history.replaceState(null, '', '/')
    await entry()
  })
  async function save(changes, refresh = true) {
    const current = await api('status')
    await api('settings', { ...current.options, ...changes })
    notify('设置已保存')
    if (refresh) await render()
  }
  const result = { home, settings, tunnels, ssh: terminal, files, browser }[
    page
  ]($('#content'), state, save)
  if (typeof result === 'function') cleanup = result
}
function home(el, s) {
  const opt = s.options,
    count = providers.filter(([id]) => opt.tunnels[id].enabled).length
  el.innerHTML = `<div class="hero"><div class="signal"><span></span>Web 服务运行中</div>
 <h2>${s.local ? '本机管理' : '远程访问'}</h2>
 <div class="details"><span>${icon('Network')} 已启用 ${count} 条隧道</span><span>${icon('ShieldCheck')} 会话至 ${time(s.expires)}</span></div>
 <svg viewBox="0 0 260 172" class="art" aria-hidden="true"><g fill="none" stroke="currentColor"><circle cx="153" cy="85" r="60"/><circle cx="153" cy="85" r="95"/><circle cx="153" cy="85" r="132"/><path d="M25 125H94L152 66L196 111H255M50 12L103 65H237"/></g><g fill="#9df4d0"><circle cx="94" cy="125" r="5"/><circle cx="103" cy="65" r="5"/><circle cx="196" cy="111" r="5"/><circle cx="152" cy="66" r="9"/></g></svg></div>
 <div class="heading"><h2>常用工具</h2></div>
 <div class="shortcuts">${[
   ['ssh', 'Terminal', 'SSH 终端', opt.favorites.length + ' 个常用连接'],
   ['files', 'FolderOpen', '文件管理', '传输与在线播放'],
   [
     'browser',
     'Globe',
     '远端浏览器',
     s.browserOnline ? '设备已就绪' : '在主机上浏览网页',
   ],
   ['settings', 'Laptop', 'Windows VPN', opt.vpn ? '已开启' : '设置访问网段'],
 ]
   .map(
     ([link, sym, title, desc]) =>
       `<a href="#${link}" class="card shortcut"><i>${icon(sym, 21)}</i>${icon('ArrowUpRight', 16)}<strong>${title}</strong><small>${esc(desc)}</small></a>`
   )
   .join('')}</div>
 <div class="heading"><h2>隧道状态</h2><a href="#tunnels">管理隧道 ${icon('ChevronRight', 15)}</a></div>
 <section class="card listing">${providers.map(([k, title], i) => `<div class="line"><div class="avatar">${icon(i === 0 ? 'Server' : 'Cloud')}</div><div class="grow"><strong>${title}</strong><small>${esc(opt.tunnels[k].domain || '未配置域名')}</small></div><span class="pill ${s.agents[i] === '进程运行中' ? 'active' : ''}">${esc(s.agents[i] || '待检查')}</span></div>`).join('')}</section>
 <p class="hint">进程状态由主机上报。请通过外网访问域名，确认端到端连通性。</p>`
}
function settings(el, s, save) {
  const { policy: p, networks, vpn, browser } = s.options
  const defs = [
    ['captcha_after', '触发验证码的失败次数'],
    ['block_after', '封禁 IP 的失败次数'],
    ['block_minutes', '封禁时长（分钟）'],
    ['failure_window_minutes', '失败记录空闲清零（分钟）'],
    ['lifetime_minutes', '会话总时长（分钟）'],
    ['idle_minutes', '空闲超时（分钟）'],
    ['captcha_seconds', '验证码时长（秒）'],
  ]
  el.innerHTML = `<form id="prefs"><section class="card"><h3>内网访问</h3>
 <p>SSH、远端浏览器和 VPN 仅能连接已授权的私有网段。Termux 本机连接可直接使用。</p>
 ${field('允许的 IPv4 网段，用逗号隔开', 'networks', networks.join(', '), 'text', 'placeholder="192.168.1.0/24, 10.0.0.0/24"')}
 <div class="row wrap">${toggle('browser', '远端浏览器', browser)}${toggle('vpn', 'Windows VPN', vpn)}</div>
 <p>Windows 客户端使用 HTTPS 面板地址和此处的管理员账号连接，按所选网段分流。</p></section>
 <section class="card"><h3>登录保护</h3><p>会话总时长与空闲超时，以先到达的时间为准。</p>
 <div class="grid">${defs.map(([k, v]) => field(v, k, p[k], 'number', 'min="1" required')).join('')}</div>${submit()}</section></form>
 <form id="password" class="card"><h3>管理员账号</h3>
 ${field('账号', 'user', s.user, 'text', 'required autocomplete="username"')}
 ${field('原密码', 'current', '', 'password', 'required autocomplete="current-password"')}
 ${field('新密码', 'password', '', 'password', 'required minlength="12" placeholder="至少 12 个字符" autocomplete="new-password"')}
 ${submit('修改并退出所有设备', 'Key')}</form>`
  bind(
    '#prefs',
    async (_, f) => {
      const fd = new FormData(f),
        policy = Object.fromEntries(defs.map(([k]) => [k, Number(fd.get(k))]))
      await save({
        policy,
        networks: fd
          .get('networks')
          .split(/[\s,，]+/)
          .filter(Boolean),
        browser: fd.has('browser'),
        vpn: fd.has('vpn'),
      })
    },
    'submit'
  )
  bind(
    '#password',
    async (_, f) => {
      await api('account', Object.fromEntries(new FormData(f)))
      await entry('账号已修改，请重新登录')
    },
    'submit'
  )
}
function tunnels(el, s, save) {
  el.innerHTML = `<p>三种入口可同时开启。只填写域名，不带协议或路径。令牌保存后不回显，更换目标时需重新输入。</p>
 <form id="tunnels">${providers
   .map(([k, title, desc], i) => {
     const t = s.options.tunnels[k]
     return `<section class="card">
 <div class="heading"><h3>${title}</h3>${toggle(k, '启用', t.enabled)}</div><p>${desc} · ${esc(s.agents[i])}</p>
 ${
   k === 'frp'
     ? `<div class="grid">${field('frps 服务域名', 'server', t.server)}${field('控制端口', 'port', t.port || 7000, 'number', 'min="1" max="65535"')}</div>
 <label>frps 受信任 CA 证书（PEM）<textarea rows="3" name="ca" placeholder="-----BEGIN CERTIFICATE-----">${esc(t.ca)}</textarea></label>
 <p>在 frps 前终止 HTTPS 并覆盖来源头，详见仓库的部署说明。</p>`
     : ''
 }
 ${k === 'cloudflare' ? '<p>在 Cloudflare 控制台将此域名指向 <code>http://127.0.0.1:17790</code>，保留原始 Host。</p>' : ''}
 <div class="grid">${field('公网域名', k + 'Domain', t.domain, 'text', 'placeholder="panel.example.com"')}
 ${field(k === 'ngrok' ? 'Authtoken' : '令牌', k + 'Token', '', 'password', 'autocomplete="new-password" placeholder="' + (s.saved[k] ? '已保存，留空保留' : '请输入令牌') + '"')}</div>
 </section>`
   })
   .join('')}${submit('应用隧道配置')}</form>`
  bind(
    '#tunnels',
    async (_, f) => {
      const fd = new FormData(f),
        tunnels = {}
      for (const [k] of providers) {
        tunnels[k] = {
          enabled: fd.has(k),
          domain: fd
            .get(k + 'Domain')
            .trim()
            .toLowerCase(),
          token: fd.get(k + 'Token').trim(),
        }
        if (k === 'frp')
          Object.assign(tunnels[k], {
            port: Number(fd.get('port')),
            server: fd.get('server').trim().toLowerCase(),
            ca: fd.get('ca').trim(),
          })
      }
      await save({ tunnels })
    },
    'submit'
  )
}
window.addEventListener('expired', () => {
  if (!loginMode && state) entry('会话已到期，请重新登录')
})
window.addEventListener('hashchange', () => {
  if (!loginMode) render()
})
window.addEventListener('unhandledrejection', (e) =>
  notify(e.reason?.message || '请求未完成')
)
render()
