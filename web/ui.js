import {
  createElement,
  LayoutDashboard,
  Terminal,
  FolderOpen,
  Globe,
  Network,
  Settings,
  LogOut,
  ArrowUpRight,
  Smartphone,
  ChevronRight,
  ArrowLeft,
  Plus,
  Cloud,
  Save,
  RefreshCw,
  File,
  FileVideo,
  Image,
  Folder,
  Upload,
  Download,
  Trash2,
  Pencil,
  Star,
  ShieldCheck,
  Server,
  Monitor,
  Lock,
  Play,
  Copy,
  Eye,
  EyeOff,
  Wifi,
  Key,
  ArrowRight,
  X,
  SquareTerminal,
  Laptop,
} from 'lucide'
export const $ = (sel) => document.querySelector(sel)
export const esc = (s) =>
  String(s ?? '').replace(
    /[&<>"']/g,
    (m) =>
      ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[
        m
      ]
  )
const icons = {
  LayoutDashboard,
  Terminal,
  FolderOpen,
  Globe,
  Network,
  Settings,
  LogOut,
  ArrowUpRight,
  Smartphone,
  ChevronRight,
  ArrowLeft,
  Plus,
  Cloud,
  Save,
  RefreshCw,
  File,
  FileVideo,
  Image,
  Folder,
  Upload,
  Download,
  Trash2,
  Pencil,
  Star,
  ShieldCheck,
  Server,
  Monitor,
  Lock,
  Play,
  Copy,
  Eye,
  EyeOff,
  Wifi,
  Key,
  ArrowRight,
  X,
  SquareTerminal,
  Laptop,
}
export const icon = (name, size = 18) =>
  createElement(icons[name], {
    width: size,
    height: size,
    'stroke-width': 1.8,
    'aria-hidden': true,
  }).outerHTML
export const logo = `<div class="brand"><svg viewBox="0 0 40 40" width="35" height="35"><rect fill="#103f43" width="40" height="40" rx="11"/><path d="M10 29V11L30 29V11" fill="none" stroke="#98f1ce" stroke-width="5" stroke-linejoin="round"/></svg>NetIn</div>`
export const field = (title, name, value = '', type = 'text', attrs = '') =>
  `<label>${title}<input type="${type}" name="${name}" value="${esc(value)}" ${attrs}></label>`
export const toggle = (name, text, on) =>
  `<label class="switch"><input name="${name}" type="checkbox" ${on ? 'checked' : ''}><span></span>${text}</label>`
export const time = (t) =>
  new Date(t * 1000).toLocaleTimeString('zh-CN', {
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  })
export const submit = (label = '保存设置', sym = 'Save') =>
  `<button type="submit" class="primary">${icon(sym)}${label}</button>`
export const native = () =>
  (/NetInHost\//.test(navigator.userAgent) ||
    /Android.*\bwv\b/.test(navigator.userAgent)) &&
  location.host === '127.0.0.1:17787'
let timer
export function notify(text) {
  const t = $('#toast')
  t.hidden = false
  t.textContent = text
  clearTimeout(timer)
  timer = setTimeout(() => (t.hidden = true), 4000)
}
export async function api(path, body) {
  const options =
    body === undefined
      ? {}
      : {
          method: 'POST',
          headers: { 'X-NetIn': '1', 'Content-Type': 'application/json' },
          body: JSON.stringify(body),
        }
  // Chromium before 64 defaults to omitting credentials even for the same origin.
  const r = await fetch('/api/' + path, {
    ...options,
    credentials: 'same-origin',
  })
  const data =
    r.status === 204
      ? {}
      : await r.json().catch(() => ({ error: '服务响应异常' }))
  if (!r.ok) {
    if (r.status === 401 && path !== 'login')
      window.dispatchEvent(new Event('expired'))
    throw Object.assign(new Error(data.error || '请求失败'), {
      status: r.status,
    })
  }
  return data
}
export function bind(selector, fn, ev = 'click') {
  const node = $(selector)
  if (!node) return
  node.addEventListener(ev, async (e) => {
    e.preventDefault()
    try {
      await fn(e, node)
    } catch (err) {
      notify(err.message || '请求失败')
    }
  })
}
export function socket(path) {
  return new WebSocket(
    (location.protocol === 'https:' ? 'wss://' : 'ws://') +
      location.host +
      '/api/' +
      path
  )
}
export function modal(html) {
  const m = $('#modal')
  if (m.open) m.close()
  m.innerHTML = `<button type="button" aria-label="关闭" class="iconbtn close">${icon('X')}</button>${html}`
  m.showModal()
  bind('#modal .close', () => m.close())
  return m
}
export function ask(title, description, confirmText = '确认', value = null) {
  return new Promise((resolve) => {
    const m =
      modal(`<form id="question"><h3>${esc(title)}</h3><p class="wrap">${esc(description)}</p>
 ${value === null ? '' : field('名称', 'value', value, 'text', 'required autofocus')}<div class="row end"><button type="button" id="cancel">取消</button>${submit(confirmText, 'ArrowRight')}</div></form>`)
    m.addEventListener('close', () => resolve(null), { once: true })
    bind('#cancel', () => m.close())
    bind(
      '#question',
      (_, f) => {
        resolve(value === null ? true : f.elements.value.value)
        m.close()
      },
      'submit'
    )
  })
}
