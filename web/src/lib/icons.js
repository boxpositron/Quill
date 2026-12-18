// Icon SVGs vendored from the allsvgicons.com registry, e.g.
// https://i.allsvgicons.com/r/mingcute:windows-line.json -> src/icons/mingcute-windows-line.svg.
// Add or refresh one with `npm run icon:add -- mingcute:linux-line`.
const modules = import.meta.glob('../icons/*.svg', {
  eager: true,
  query: '?raw',
  import: 'default',
})

const icons = Object.fromEntries(
  Object.entries(modules).map(([path, svg]) => [path.split('/').pop().replace(/\.svg$/, ''), svg]),
)

export function iconSvg(name) {
  return icons[name] || ''
}
