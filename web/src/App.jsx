import React, { useEffect, useMemo, useRef, useState } from 'react'
import Keypad from './components/Keypad.jsx'

/*
  UI behavior notes:
  - Theme tokens live in styles.css under [data-theme="chrome"].
  - Timings use CSS vars --anim-fast/--anim-med. Keep transforms-only.
*/

const SERVER = import.meta?.env?.VITE_SERVER_ORIGIN || 'http://192.168.122.1:8088'

function useEventStream(url) {
  const [connected, setConnected] = useState(false)
  const [lastEvent, setLastEvent] = useState(null)
  const [stats, setStats] = useState(null)
  const esRef = useRef(null)
  const [game, setGame] = useState({ round: 1, pin_len: 4, cracked: false, winner_ip: null, attempts_to_solve: null, lock_until: 0 })

  useEffect(() => {
    const es = new EventSource(url)
    esRef.current = es

    es.addEventListener('open', () => setConnected(true))
    es.addEventListener('error', () => setConnected(false))

    es.addEventListener('hello', (e) => {
      try { setLastEvent(JSON.parse(e.data)) } catch {}
    })

    es.addEventListener('stats', (e) => {
      try {
        const frame = JSON.parse(e.data)
        const data = frame?.data || frame
        setStats(data)
        if (data) {
          setGame(g => ({
            ...g,
            round: typeof data.round === 'number' ? data.round : g.round,
            pin_len: typeof data.pin_len === 'number' ? data.pin_len : g.pin_len,
            cracked: !!data.cracked,
            winner_ip: data.winner_ip || null,
            attempts_to_solve: data.attempts_to_solve || null,
            lock_until: typeof data.lock_until === 'number' ? data.lock_until : (g.lock_until || 0),
          }))
        }
      } catch {}
    })

    es.addEventListener('message', (e) => {
      try {
        const payload = JSON.parse(e.data)
        setLastEvent(payload)
      } catch {}
    })

    es.addEventListener('win', (e) => {
      try {
        const frame = JSON.parse(e.data)
        const d = frame?.data || {}
        setGame(g => ({...g, cracked: true, winner_ip: d.ip || null, attempts_to_solve: d.attempts || null }))
      } catch {}
    })

    es.addEventListener('round', (e) => {
      try {
        const frame = JSON.parse(e.data)
        const d = frame?.data || {}
        setGame(g => ({...g, round: d.round || g.round+1, pin_len: d.pin_len || g.pin_len, cracked: false, winner_ip: null, attempts_to_solve: null }))
      } catch {}
    })

    es.addEventListener('lockdown', (e) => {
      try {
        const frame = JSON.parse(e.data)
        const d = frame?.data || {}
        if (typeof d.until === 'number') {
          setGame(g => ({...g, lock_until: d.until}))
        }
      } catch {}
    })

    es.addEventListener('trap', (e) => {
      // nothing to store long-term; UI can show a quick flash
      try { JSON.parse(e.data) } catch {}
    })

    return () => es.close()
  }, [url])

  return { connected, esRef, lastEvent, stats, game }
}

// Time format HH:mm:ss for compact rows
function fmtClock(ts){
  const d = new Date((ts||0)*1000)
  const hh = d.getHours().toString().padStart(2,'0')
  const mm = d.getMinutes().toString().padStart(2,'0')
  const ss = d.getSeconds().toString().padStart(2,'0')
  return `${hh}:${mm}:${ss}`
}

function TopStrip({ connected, game, total, success, unique, aps }){
  const [now, setNow] = useState(() => Math.floor(Date.now()/1000))
  useEffect(() => {
    const id = setInterval(() => setNow(Math.floor(Date.now()/1000)), 500)
    return () => clearInterval(id)
  }, [])
  const remaining = Math.max(0, (game?.lock_until || 0) - now)
  let banner = null
  if (remaining > 0) {
    banner = <div className="banner warn">LOCKDOWN {remaining}s</div>
  } else if (game?.cracked) {
    banner = <div className="banner ok">Cracked by {game.winner_ip || 'unknown'} in {game.attempts_to_solve ?? '?'} attempts</div>
  } else {
    banner = <div className="banner">Round {game?.round ?? 1} — PIN len {game?.pin_len ?? 4}</div>
  }
  return (
    <div className="topstrip">
      <div className="lcd-slim">
        <span title="Total attempts">T:<b>{total}</b></span>
        <span title="Success">S:<b>{success}</b></span>
        <span title="Unique IPs">U:<b>{unique}</b></span>
        <span title="Attempts/sec" className="aps-slim">APS:<b>{aps.toFixed(2)}</b></span>
      </div>
      <div className="center">{banner}</div>
      <div className="connpill" aria-live="polite">
        <span className={connected ? 'dot ok' : 'dot err'} /> {connected ? 'Connected' : 'Reconnecting'}
      </div>
    </div>
  )
}

function LCD({ total, unique, success, aps, statusText, pulse }) {
  return (
    <div className={`lcd ${pulse ? 'pulse' : ''}`}>
      <div className="lcd-grid">
        <div className="lcd-stat">
          <div className="label">Total</div>
          <div className="value">{total}</div>
        </div>
        <div className="lcd-stat">
          <div className="label">Unique IPs</div>
          <div className="value">{unique}</div>
        </div>
        <div className="lcd-stat">
          <div className="label">Success</div>
          <div className="value">{success}</div>
        </div>
      </div>
      <div className="aps">
        <div className="badge">APS</div>
        <div className="bar" aria-label={`Attempts per second: ${aps.toFixed(2)}`}><span style={{width: `${Math.min(100, aps * 20)}%`}} /></div>
        <div className="badge">{aps.toFixed(2)}</div>
      </div>
    </div>
  )
}

/* legacy keypad removed (now using components/Keypad.jsx) */

function TopOffenders({ items }) {
  const top = (items || []).slice(0,5)
  const max = top.reduce((m, [,c]) => Math.max(m, c), 0) || 1
  return (
    <div className="panel">
      <div className="panel-title">Top IPs</div>
      <div className="bars">
        {top.map(([ip, c]) => (
          <div className="barrow" key={ip} title={`${ip} • ${c}`}>
            <div className="ip" title={ip}>{ip}</div>
            <div className="barwrap"><div className="barfill" style={{width: `${(c/max)*100}%`}} /></div>
          </div>
        ))}
      </div>
    </div>
  )
}

function Vectors({ items }) {
  const top = (items || []).slice(0,5)
  const max = top.reduce((m, [,c]) => Math.max(m, c), 0) || 1
  return (
    <div className="panel">
      <div className="panel-title">Top Vectors</div>
      <div className="bars">
        {top.map(([v, c]) => (
          <div className="barrow" key={v} title={`${v} • ${c}`}>
            <div className="ip ellipsis" title={v}>{v}</div>
            <div className="barwrap"><div className="barfill" style={{width: `${(c/max)*100}%`}} /></div>
          </div>
        ))}
      </div>
    </div>
  )
}

function classifyVector(msg, trapsSet){
  if (typeof msg !== 'string') return null
  if (trapsSet && trapsSet.has(msg)) return 'TRAP'
  const m = msg.match(/^PIN\s+(\d{2,8})$/)
  if (!m) return null
  const d = m[1]
  if (/^(\d)\1+$/.test(d)) return 'common'
  if (d.includes('0123') || d.includes('1234') || d.includes('2345')) return 'seq'
  return null
}

function EventRow({ evt, trapsSet, onToggleIp, onCopyIp, onCloseAllPopovers }){
  const status = evt.blocked ? 'LOCK' : (evt.ok ? 'OK' : 'DENY')
  const method = evt.method || 'HTTP1'
  const vec = (evt.vector ? String(evt.vector).toUpperCase() : null) || classifyVector(evt.msg, trapsSet)
  const [show, setShow] = useState(false)
  useEffect(() => {
    function onEsc(e){ if(e.key==='Escape'){ setShow(false) } }
    window.addEventListener('keydown', onEsc)
    return () => window.removeEventListener('keydown', onEsc)
  }, [])
  return (
    <div className={`log-row row ${evt.new ? 'new' : ''} ${evt.ok ? 'flash-ok' : (evt.blocked ? 'flash-warn' : 'flash-deny')}`}>
      <div className="time mono muted">{fmtClock(evt.ts||0)}</div>
      <div className="ip mono ellipsis ipcell" title={evt.ip}>
        <button className="ip-btn" onClick={() => onToggleIp?.(evt.ip)} aria-label={`Filter by IP ${evt.ip}`} title={`Filter by IP ${evt.ip}`}>
          {evt.ip}
        </button>
        <button className="copy-btn" aria-label={`Copy IP ${evt.ip}`} title="Copy IP" onClick={(e)=>{e.stopPropagation(); onCopyIp?.(evt.ip)}}>
          📋
        </button>
      </div>
      <div className="msg mono ellipsis" title={evt.msg}>{evt.msg || ''}</div>
      <div className="badges">
        <span className={`badge ${evt.blocked ? 'b-lock' : (evt.ok ? 'b-ok' : 'b-deny')}`} title={status}>{status}</span>
        <span className={`badge ${method==='HTTP1'?'b-http1':method==='WS'?'b-ws':method==='GraphQL'?'b-graphql':method==='KEYPAD'?'b-keypad':'b-http1'}`} title={method}>{method}</span>
        {vec && <span className="badge b-vec" title={vec}>{vec}</span>}
      </div>
      <div className="info-wrap">
        <button className="info-btn" aria-label="Details" onClick={()=> setShow(s=>!s)} onFocus={()=>setShow(true)}>
          ⓘ
        </button>
        {show && <div className="overlay" onClick={()=>setShow(false)} aria-hidden="true" />}
        <div className={`tip ${show?'show':''}`} role="dialog" aria-modal="true">
          <h4>Details</h4>
          <dl>
            <dt>timestamp</dt><dd>{new Date((evt.ts||0)*1000).toISOString()}</dd>
            {evt.ua && (<><dt>user agent</dt><dd className="ellipsis" title={evt.ua}>{evt.ua}</dd></>)}
            <dt>protocol</dt><dd>{(evt.proto || 'HTTP')}{typeof evt.port==='number' ? `:${evt.port}` : ''}</dd>
            {evt.blocked && (<><dt>blocked</dt><dd>true</dd></>)}
          </dl>
        </div>
      </div>
    </div>
  )
}

function EventLog({ events, trapsSet, onToggleIp, onCopyIp }){
  const ref = useRef(null)
  useEffect(() => {
    if (ref.current) {
      ref.current.scrollTop = ref.current.scrollHeight
    }
  }, [events])
  return (
    <div className="panel">
      <div className="panel-title">Event Log</div>
      <div className="log" ref={ref}>
        {(events || []).map((e) => (
          <EventRow key={e.id} evt={e} trapsSet={trapsSet} onToggleIp={onToggleIp} onCopyIp={onCopyIp} />
        ))}
      </div>
    </div>
  )
}

function Safe({ shaking, dialNudge, dialSuccess, showOpen }) {
  return (
    <div className={`safe ${shaking ? 'shake' : ''}`}>
      <div className="bezel" />
      <div className={`dial ${dialNudge ? 'nudge' : ''} ${dialSuccess ? 'success' : ''}`}>
        {showOpen && <div className="badge" style={{position:'absolute', top:'-14px', background:'#032916', borderColor:'#0f6b42', color:'#68ffbe'}}>OPEN</div>}
      </div>
    </div>
  )
}

function Leaders({ items }) {
  const top = (items || []).slice(0,5)
  return (
    <div className="panel">
      <div className="panel-title">Leaders</div>
      <div className="list">
        {top.map(([ip, wins, best]) => (
          <div className="row" key={ip}><span>{ip}</span><span className="muted">{wins} win{wins===1?'':'s'}{typeof best==='number' ? ` (best ${best})` : ''}</span></div>
        ))}
      </div>
    </div>
  )
}

function TopMethods({ items }) {
  const top = (items || []).slice(0,3)
  const max = top.reduce((m, [,c]) => Math.max(m, c), 0) || 1
  return (
    <div className="panel">
      <div className="panel-title">Top Methods</div>
      <div className="bars">
        {top.map(([m, c]) => (
          <div className="barrow" key={m} title={`${m} • ${c}`}>
            <div className="ip ellipsis" title={m}>{m}</div>
            <div className="barwrap"><div className="barfill" style={{width: `${(c/max)*100}%`}} /></div>
          </div>
        ))}
      </div>
    </div>
  )
}

export default function App() {
  const { connected, lastEvent, stats, game } = useEventStream(`${SERVER}/sse`)
  const [liveStats, setLiveStats] = useState(null)
  const [events, setEvents] = useState([])
  const timesRef = useRef([])
  const [showKeypad, setShowKeypad] = useState(false)
  const trapSet = useMemo(() => {
    const arr = ((liveStats?.top_vectors || stats?.top_vectors) || [])
    const known = new Set()
    for (const [m] of arr) { if (typeof m === 'string' && /PIN\s+(0000|1234|1111)/.test(m)) known.add(m) }
    return known
  }, [stats, liveStats])

  // Filters
  const [filters, setFilters] = useState(() => { try { return JSON.parse(sessionStorage.getItem('us:filters')||'{}') } catch { return {} } })
  useEffect(() => { try { sessionStorage.setItem('us:filters', JSON.stringify(filters||{})) } catch {} }, [filters])
  const toggleIpFilter = (ip) => setFilters(prev => ({...prev, fIp: (prev?.fIp === ip ? '' : ip)}))
  // Toast for copy feedback
  const [toast, setToast] = useState({ show: false, text: '' })
  const toastTimer = useRef(0)
  const showToast = (text) => {
    setToast({ show: true, text })
    if (toastTimer.current) window.clearTimeout(toastTimer.current)
    const dur = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 1000 : 1500
    toastTimer.current = window.setTimeout(() => setToast({ show: false, text: '' }), dur)
  }
  const copyIp = async (ip) => {
    try { await navigator.clipboard?.writeText?.(ip) } catch {}
    showToast('Copied')
  }

  // Poll stats periodically to keep counters/leaderboards fresh
  useEffect(() => {
    let stop = false
    async function tick() {
      try {
        const r = await fetch(`${SERVER}/stats`)
        if (r.ok) {
          const j = await r.json()
          if (!stop) setLiveStats(j)
        }
      } catch {}
      if (!stop) setTimeout(tick, 2000)
    }
    tick()
    return () => { stop = true }
  }, [])

  // Handle incoming SSE events -> local log (max 50)
  useEffect(() => {
    if (!lastEvent) return
    if (lastEvent.type === 'attack' && lastEvent.data) {
      const d = lastEvent.data
      const ts = (typeof lastEvent.ts === 'number') ? lastEvent.ts : Math.floor(Date.now()/1000)
      const ev = {
        id: (typeof d.id !== 'undefined') ? `srv-${d.id}` : `${ts}-${d.ip}-${d.msg}-${Math.random().toString(36).slice(2)}`,
        ts,
        ip: d.ip,
        ok: !!d.ok,
        msg: d.msg || '',
        method: d.method || 'HTTP1',
        ua: d.ua || null,
        proto: d.proto || null,
        port: d.port,
        blocked: !!d.blocked,
        new: true,
      }
      setEvents(prev => [ev, ...prev].slice(0,50))

      const nowMs = Date.now()
      const arr = timesRef.current
      arr.push(nowMs)
      while (arr.length && nowMs - arr[0] > 10000) arr.shift()
    }
  }, [lastEvent])

  // Apply theme once
  useEffect(() => { document.documentElement.setAttribute('data-theme','chrome') }, [])

  const aps = useMemo(() => {
    const arr = timesRef.current
    const now = Date.now()
    while (arr.length && now - arr[0] > 10000) arr.shift()
    return arr.length / 10
  }, [events, lastEvent])

  // Prefer SSE stats; fall back to polled stats
  const s = stats || liveStats || {}

  // Derived filtered events
  const filteredEvents = useMemo(() => {
    const f = filters || {}
    const q = (f.fQuery || '').toLowerCase()
    return (events || []).filter(e => {
      const st = f.fStatus || 'all'
      const m = f.fMethod || 'all'
      const ipExact = (f.fIp || '').trim()
      const status = e.blocked ? 'lock' : (e.ok ? 'ok' : 'deny')
      if (st !== 'all' && st !== status) return false
      const method = e.method || 'HTTP1'
      if (m !== 'all' && m !== method) return false
      if (ipExact && e.ip !== ipExact) return false
      if (q) {
        const hay = `${e.ip || ''} ${e.msg || ''}`.toLowerCase()
        if (!hay.includes(q)) return false
      }
      return true
    })
  }, [events, filters])

  function FiltersBar(){
    const f = filters || {}
    const set = (k,v) => setFilters(prev => ({...prev, [k]: v}))
    return (
      <div className="filters">
        <div className="group" role="group" aria-label="Status filter">
          {['all','ok','deny','lock'].map(v => (
            <button key={v} className={`chip ${f.fStatus===v?'on':''}`} onClick={() => set('fStatus', v)}>{v.toUpperCase()}</button>
          ))}
        </div>
        <div className="group" role="group" aria-label="Method filter">
          {['all','HTTP1','WS','GraphQL','KEYPAD'].map(v => (
            <button key={v} className={`chip ${f.fMethod===v?'on':''}`} onClick={() => set('fMethod', v)}>{v}</button>
          ))}
        </div>
        {!!f.fIp && (
          <div className="group" aria-label="IP filter">
            <span className="chip on" title={`IP: ${f.fIp}`}>
              IP: {f.fIp}
              <button className="chip-x" aria-label="Clear IP filter" onClick={() => set('fIp','')}>×</button>
            </span>
          </div>
        )}
        <input className="search" placeholder="Search ip/msg" value={f.fQuery||''} onChange={e => set('fQuery', e.target.value)} />
      </div>
    )
  }

  return (
    <div className="wrap">
      <TopStrip connected={connected} game={game}
        total={(s.attempts_total ?? s.total) ?? 0}
        success={s.success_total ?? 0}
        unique={s.unique_ips ?? 0}
        aps={aps}
      />

      <FiltersBar />

      <div className="grid newgrid">
        <div className="col-main">
          <EventLog events={filteredEvents} trapsSet={trapSet} onToggleIp={toggleIpFilter} onCopyIp={copyIp} />
        </div>
        <div className="col-side">
          <div className="sideheader">
            <button className={`chip ${showKeypad ? 'on' : ''}`} onClick={()=>setShowKeypad(s=>!s)}>Keypad</button>
          </div>
          <div className="panels">
            <TopOffenders items={s.top_ips || []} />
            <Vectors items={s.top_vectors || []} />
            <TopMethods items={s.top_methods || []} />
          </div>
          {showKeypad && (
            <Keypad pinLen={game.pin_len || 4} onLocalAttempt={(evt)=>{
              const e = { ...evt, id: `local-${evt.ts}-${Math.random().toString(36).slice(2)}`, new: true }
              setEvents(prev => [e, ...prev].slice(0, 50))
            }} />
          )}
          <Leaders items={s.leaderboard || []} />
        </div>
      </div>
      {toast.show && (
        <div className="toast" role="status" aria-live="polite">{toast.text}</div>
      )}
    </div>
  )
}
