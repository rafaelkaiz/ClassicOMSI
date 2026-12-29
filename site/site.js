const agent = navigator.userAgent
const os = /Android|iPhone|iPad/.test(agent) ? '' : /Windows/.test(agent) ? 'windows' : /Mac OS/.test(agent) ? 'macos' : /Linux/.test(agent) ? 'linux' : ''
const row = os && document.querySelector(`tr[data-os="${os}"]`)
if (row) {
  row.classList.add('yours')
  const get = document.getElementById('get')
  get.textContent = `${get.dataset.label} ${row.querySelector('th').firstChild.textContent}`
  // A Mac's browser does not tell its processor, so its two files are left to choose from
  if (os !== 'macos') get.href = row.querySelector('[data-main]').href
}

const still = matchMedia('(prefers-reduced-motion: reduce)').matches

// The street at six hours of a June day, blended as the clock is moved
const hours = [['0500', 300], ['0700', 420], ['1300', 780], ['1930', 1170], ['2050', 1250], ['2230', 1350]]
const day = document.getElementById('day')
const hour = document.getElementById('hour')
const time = document.getElementById('time')
const box = day.querySelector('.hours')
const noon = box.querySelector('img')
const views = hours.map(([name]) => {
  if (name === '1300') return noon
  const img = new Image()
  img.alt = ''
  img.src = `${day.dataset.img}${name}.jpg`
  return img
})
box.replaceChildren(...views)
function showHour() {
  const at = Number(hour.value)
  const from = Math.min(Math.floor(at), hours.length - 2)
  const part = at - from
  views.forEach((img, i) => { img.style.opacity = i === from ? 1 : i === from + 1 ? part : 0 })
  const minutes = Math.round((hours[from][1] + (hours[from + 1][1] - hours[from][1]) * part) / 5) * 5
  time.textContent = `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`
  hour.setAttribute('aria-valuetext', time.textContent)
}
hour.addEventListener('input', showHour)
showHour()
if (!still) Promise.all(views.map(img => img.decode())).then(() => {
  let touched = false
  hour.addEventListener('pointerdown', () => { touched = true })
  hour.addEventListener('keydown', () => { touched = true })
  const begin = performance.now()
  const run = now => {
    if (touched) return
    const t = Math.min((now - begin - 1200) / 7000, 1)
    if (t > 0) { hour.value = 2 + 2.3 * (t < .5 ? 2 * t * t : 1 - 2 * (1 - t) ** 2); showHour() }
    if (t < 1) requestAnimationFrame(run)
  }
  requestAnimationFrame(run)
}).catch(() => {})

// A bus's destination display: lines of the maps of OMSI 2, in 120 by 18 dots
const sign = document.getElementById('sign')
const places = [['92', 'Freudstr.'], ['U1', 'Ruhleben'], ['76', 'Krankenhaus'], ['5E', 'Fernbahnhof'], ['', 'ClassicOMSI']]
const cols = 120, rows = 18, dot = sign.width / cols
const pen = Object.assign(document.createElement('canvas'), { width: cols, height: rows }).getContext('2d', { willReadFrequently: true })
function dots([line, place]) {
  pen.clearRect(0, 0, cols, rows)
  pen.fillStyle = '#fff'
  pen.textBaseline = 'alphabetic'
  pen.font = 'bold 17px Arial, sans-serif'
  if (line) pen.fillText(line, 2, 15)
  pen.font = 'bold 14px Arial, sans-serif'
  const left = line ? 30 : 2
  pen.fillText(place, line ? left : Math.round((cols - pen.measureText(place).width) / 2), 14, cols - left - 1)
  const data = pen.getImageData(0, 0, cols, rows).data
  return Array.from({ length: cols * rows }, (_, i) => data[i * 4 + 3] > 120)
}
const face = sign.getContext('2d')
function drawSign(now, next, edge) {
  face.fillStyle = '#050705'
  face.fillRect(0, 0, sign.width, sign.height)
  for (let i = 0; i < cols * rows; i++) {
    const x = i % cols, y = Math.floor(i / cols)
    face.fillStyle = (x < edge ? next : now)[i] ? '#e6f23a' : '#171c14'
    face.beginPath()
    face.arc((x + .5) * dot, (y + .5) * dot, dot * .41, 0, 7)
    face.fill()
  }
}
let place = 0, shown = dots(places[0])
drawSign(shown, shown, 0)
if (!still) setInterval(() => {
  if (document.hidden || scrollY > innerHeight) return
  const next = dots(places[place = (place + 1) % places.length])
  let edge = 0
  const turn = () => {
    drawSign(shown, next, edge += 6)
    if (edge < cols) requestAnimationFrame(turn)
    else shown = next
  }
  turn()
}, 3600)

for (const box of document.querySelectorAll('.compare')) {
  box.querySelector('input').addEventListener('input', e => box.style.setProperty('--cut', `${e.target.value}%`))
}

// The bus drives down the line as the page is read
const bus = document.getElementById('bus')
const route = bus.parentElement
function drive() {
  const r = route.getBoundingClientRect()
  const way = Math.max(0, Math.min(innerHeight * .45 - r.top, r.height - bus.offsetHeight))
  bus.style.transform = `translateY(${way}px)`
}
addEventListener('scroll', drive, { passive: true })
addEventListener('resize', drive)
drive()
