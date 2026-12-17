import { build } from 'esbuild'

// esbuild's object-spread helper saves a reference before any module runs.
// On WebView 51 the missing function has to be installed before this happens.
const prelude = `
if (!Object.getOwnPropertyDescriptors) {
  Object.defineProperty(Object, 'getOwnPropertyDescriptors', {
    configurable: true, writable: true,
    value: function (obj) {
      var output = Object.create(null);
      Reflect.ownKeys(obj).forEach(function (key) {
        output[key] = Object.getOwnPropertyDescriptor(obj, key);
      });
      return output;
    }
  });
}
`
await build({
  entryPoints: ['main.js'],
  bundle: true,
  minify: true,
  outdir: 'dist',
  target: ['chrome51', 'firefox110', 'safari16'],
  banner: { js: prelude },
})
