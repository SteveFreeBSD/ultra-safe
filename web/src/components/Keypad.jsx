import React, { useState, useEffect, useRef } from 'react'

export default function Keypad({ pinLen = 4, onLocalAttempt }) {
  const [entry, setEntry] = useState('')
  const maxLen = Math.max(1, Number(pinLen) || 4)
  const keys = ['1','2','3','4','5','6','7','8','9','0']
  const wrapRef = useRef(null)

  function handleEnter() {
    const n = (entry || '').slice(0, maxLen)
    const evt = {
      ts: Math.floor(Date.now()/1000),
      ip: 'local',
      msg: 'PIN ' + (n || '').padStart(maxLen, '0'),
      ok: false,
      method: 'KEYPAD',
      vector: 'local',
      proto: 'UI',
      ua: null,
      port: null,
      blocked: false,
    }
    onLocalAttempt?.(evt)
    setEntry('')
  }

  useEffect(() => {
    const onKey = (e) => {
      if (!wrapRef.current) return
      if (!wrapRef.current.contains(document.activeElement)) return
      if (e.key === 'Enter') { e.preventDefault(); handleEnter(); return }
      if (e.key === 'Backspace') { e.preventDefault(); setEntry(s => s.slice(0, -1)); return }
      if (/^[0-9]$/.test(e.key)) { setEntry(s => (s + e.key).slice(0, maxLen)); }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [maxLen])

  return (
    <div className="panel" ref={wrapRef}>
      <div className="panel-title" style={{display:'flex',justifyContent:'space-between',alignItems:'center'}}>
        Keypad <span className="muted" style={{fontSize:12}}>len {maxLen}</span>
      </div>
      <div className="keypad" role="group" aria-label="Local keypad">
        <div className="display mono" aria-live="polite" title={entry || 'enter code'}>{entry || 'enter code'}</div>
        {keys.map(k => (
          <button key={k} className="key" aria-label={`Key ${k}`} onClick={() => setEntry(s => (s + k).slice(0, maxLen))}>{k}</button>
        ))}
        <button className="key secondary" aria-label="Clear" onClick={() => setEntry('')}>Clear</button>
        <button className="key accent" aria-label="Enter" onClick={handleEnter}>Enter</button>
      </div>
    </div>
  )
}

