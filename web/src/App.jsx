import React, { useEffect, useMemo, useRef, useState } from 'react'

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

  useEffect(() => {
    const es = new EventSource(url)
    esRef.current = es

    es.addEventListener('open', () => setConnected(true))
    es.addEventListener('error', () => setConnected(false))

    es.addEventListener('hello', (e) => {
      try { setLastEvent(JSON.parse(e.data)) } catch {}
    })

    es.addEventListener('stats', (e) => {
      try { setStats(JSON.parse(e.data)?.data) } catch {}
    })

    es.addEventListener('message', (e) => {
      try {
        const payload = JSON.parse(e.data)
        setLastEvent(payload)
      } catch {}
    })

    return () => es.close()
  }, [url])

  return { connected, esRef, lastEvent, stats }
}

function TopBar({ connected }) {
  return (
    <div className="topbar">
      <div className="brand">UltraSafe</div>
      <div className="status">
        <span className={connected ? 'dot ok' : 'dot err'} />
        {connected ? 'Live' : 'Disconnected'}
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

function Keypad({ onSubmit }) {
  const [input, setInput] = useState('')
  const keys = ['1','2','3','4','5','6','7','8','9','*','0','#']
  return (
    <div className="keypad">
      <div className="display">{input || 'ENTER CODE'}</div>
      <div className="keys">
        {keys.map(k => (
          <button key={k} className="key" aria-label={`Key ${k}`} onClick={e => {
            e.currentTarget.classList.remove('glow');
            // eslint-disable-next-line no-unused-expressions
            e.currentTarget.offsetHeight;
            e.currentTarget.classList.add('glow');
            setInput(v => (v + k).slice(0, 10))
          }}>{k}</button>
        ))}
      </div>
      <div className="key-actions">
        <button className="btn" onClick={() => setInput('')}>Clear</button>
        <button className="btn accent" aria-label="Enter" onClick={() => { onSubmit?.(input); setInput('') }}>Enter</button>
      </div>
    </div>
  )
}

function TopOffenders({ items }) {
  const top = (items || []).slice(0,5)
  const max = top.reduce((m, [,c]) => Math.max(m, c), 0) || 1
  return (
    <div className="panel">
      <div className="panel-title">Top IPs</div>
      <div className="bars">
        {top.map(([ip, c]) => (
          <div className="barrow" key={ip}>
            <div className="ip" title={ip}>{ip}</div>
            <div className="barwrap"><div className="barfill" style={{width: `${(c/max)*100}%`}} /></div>
            <div className="muted" style={{minWidth:40,textAlign:'right'}}>{c}</div>
          </div>
        ))}
      </div>
    </div>
  )
}

function Vectors({ items }) {
  return (
    <div className="panel">
      <div className="panel-title">Top Vectors</div>
      <div className="list">
        {(items || []).map(([v, c]) => (
          <div className="row" key={v}><span>{v}</span><span className="muted">{c}</span></div>
        ))}
      </div>
    </div>
  )
}

function EventLog({ events }) {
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
          <div key={e.id} className={`log-row ${e.ok ? 'flash-ok' : 'flash-deny'}`}>
            <span className="badge">{e.ok ? 'OK' : 'DENY'}</span>
            <span className="muted">{new Date((e.ts||0)*1000).toLocaleTimeString()}</span>
            <span className="ip">{e.ip}</span>
            <span className="msg">{e.msg || ''}</span>
          </div>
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

export default function App() {
  const { connected, lastEvent, stats } = useEventStream(`${SERVER}/sse`)
  const [unlocked, setUnlocked] = useState(false)
  const [shake, setShake] = useState(false)
  const [liveStats, setLiveStats] = useState(null)
  const [events, setEvents] = useState([])
  const [dialNudge, setDialNudge] = useState(false)
  const [dialSuccess, setDialSuccess] = useState(false)
  const [showOpen, setShowOpen] = useState(false)
  const [lcdPulse, setLcdPulse] = useState(false)
  const timesRef = useRef([])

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

  // Handle incoming SSE events -> animations + local log (max 50)
  useEffect(() => {
    if (!lastEvent) return
    if (lastEvent.type === 'attack' && lastEvent.data) {
      const d = lastEvent.data
      const ts = (typeof lastEvent.ts === 'number') ? lastEvent.ts : Math.floor(Date.now()/1000)
      const ev = { id: `${ts}-${Math.random().toString(36).slice(2)}`, ts, ip: d.ip, ok: !!d.ok, msg: d.msg || '' }
      setEvents(prev => [ev, ...prev].slice(0,50))

      const nowMs = Date.now()
      const arr = timesRef.current
      arr.push(nowMs)
      while (arr.length && nowMs - arr[0] > 10000) arr.shift()

      setLcdPulse(true); const t1 = setTimeout(() => setLcdPulse(false), 180)
      setDialNudge(true); const t2 = setTimeout(() => setDialNudge(false), 220)
      if (ev.ok) {
        setDialSuccess(true); const t3 = setTimeout(() => setDialSuccess(false), 400)
        setShowOpen(true); const t4 = setTimeout(() => setShowOpen(false), 1000)
        void t3; void t4
      }
      setShake(true); const t5 = setTimeout(() => setShake(false), 250)
      return () => { clearTimeout(t1); clearTimeout(t2); clearTimeout(t5) }
    }
  }, [lastEvent])

  // Apply theme once
  useEffect(() => { document.documentElement.setAttribute('data-theme','chrome') }, [])

  const statusText = unlocked ? 'UNLOCKED' : (connected ? 'MONITORING' : 'OFFLINE')

  function handleSubmit(code) {
    const ok = (code === '0420' || code === '1337')
    if (ok) setUnlocked(true)
    const ts = Math.floor(Date.now()/1000)
    const ev = { id: `local-${ts}-${Math.random().toString(36).slice(2)}`, ts, ip: 'local', ok, msg: `KEYPAD ${code || '(empty)'}` }
    setEvents(prev => [ev, ...prev].slice(0,50))
    setLcdPulse(true); setTimeout(() => setLcdPulse(false), 160)
    setDialNudge(true); setTimeout(() => setDialNudge(false), 200)
    if (ok) { setDialSuccess(true); setTimeout(() => setDialSuccess(false), 380); setShowOpen(true); setTimeout(() => setShowOpen(false), 1000) }
    setShake(true); setTimeout(() => setShake(false), 220)
  }

  const aps = useMemo(() => {
    const arr = timesRef.current
    const now = Date.now()
    while (arr.length && now - arr[0] > 10000) arr.shift()
    return arr.length / 10
  }, [events, lastEvent])

  return (
    <div className="wrap">
      <TopBar connected={connected} />

      <div className="grid">
        <div className="left">
          <Safe shaking={shake} dialNudge={dialNudge} dialSuccess={dialSuccess} showOpen={showOpen} />
          <LCD
            total={(liveStats?.attempts_total ?? liveStats?.total ?? stats?.attempts_total ?? stats?.total) ?? 0}
            unique={(liveStats?.unique_ips ?? stats?.unique_ips) ?? 0}
            success={(liveStats?.success_total ?? stats?.success_total) ?? 0}
            aps={aps}
            statusText={statusText}
            pulse={lcdPulse}
          />
          <Keypad onSubmit={handleSubmit} />
        </div>
        <div className="right">
          <div className="panels">
            <TopOffenders items={(liveStats?.top_ips || stats?.top_ips) || []} />
            <Vectors items={(liveStats?.top_vectors || stats?.top_vectors) || []} />
          </div>
          <EventLog events={events} />
        </div>
      </div>
    </div>
  )
}
