// Android 7 can ship with a Chromium 51 WebView.
import ResizeObserverFallback from 'resize-observer-polyfill'
if (!window.globalThis) window.globalThis = window
if (!window.queueMicrotask)
  window.queueMicrotask = (run) =>
    Promise.resolve()
      .then(run)
      .catch((err) => {
        setTimeout(() => {
          throw err
        }, 0)
      })
if (!Promise.prototype.finally)
  Promise.prototype.finally = function (run) {
    if (typeof run !== 'function') return this.then(run, run)
    const P = this.constructor
    return this.then(
      (value) => P.resolve(run()).then(() => value),
      (err) =>
        P.resolve(run()).then(() => {
          throw err
        })
    )
  }
if (!String.prototype.padStart)
  String.prototype.padStart = function (length, fill = ' ') {
    const value = String(this)
    const missing = Math.floor(length) - value.length
    const padding = String(fill)
    return missing > 0 && padding
      ? padding.repeat(Math.ceil(missing / padding.length)).slice(0, missing) +
          value
      : value
  }
// xterm uses deref() for the current window in a WeakMap keyed by that window.
// On pre-WeakRef engines the reference lives as long as the page.
if (!window.WeakRef)
  window.WeakRef = class {
    constructor(value) {
      this.value = value
    }
    deref() {
      return this.value
    }
  }
if (!window.ResizeObserver) window.ResizeObserver = ResizeObserverFallback
if (!Object.hasOwn)
  Object.hasOwn = (v, k) => Object.prototype.hasOwnProperty.call(v, k)
if (!Object.entries)
  Object.entries = (x) => Object.keys(x).map((k) => [k, x[k]])
if (!Object.values) Object.values = (x) => Object.keys(x).map((k) => x[k])
if (!Object.fromEntries)
  Object.fromEntries = (entries) => {
    const result = Object.create(null)
    for (const [name, value] of entries) result[name] = value
    return result
  }
if (!Array.prototype.flatMap)
  Array.prototype.flatMap = function (fn) {
    return [].concat(...this.map(fn))
  }
if (!Element.prototype.replaceChildren)
  Element.prototype.replaceChildren = function (...nodes) {
    this.textContent = ''
    for (const node of nodes)
      this.appendChild(
        typeof node === 'string' ? document.createTextNode(node) : node
      )
  }
if (!Element.prototype.append)
  Element.prototype.append = function (...nodes) {
    for (const node of nodes)
      this.appendChild(
        typeof node === 'string' ? document.createTextNode(node) : node
      )
  }
