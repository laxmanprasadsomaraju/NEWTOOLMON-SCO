'use client'
/** Records a voice note or the screen, and hands it over as a file. Nothing leaves the browser before Stop. */
import { Mic, MonitorUp, Square, X } from 'lucide-react'
import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { toast } from 'sonner'
import { Button, Tip } from '@/components/ui'

type Kind = 'voice' | 'screen'
const LONGEST = 15 * 60, LARGEST = 95 * 1024 * 1024
/** What the browser can write, best first, and the ending the server tells the type by. */
const FORMS: Record<Kind, [string, string][]> = { voice: [['audio/webm;codecs=opus', 'weba'], ['audio/mp4', 'm4a']], screen: [['video/webm;codecs=vp9,opus', 'webm'], ['video/webm', 'webm'], ['video/mp4', 'mp4']] }
const formOf = (k: Kind) => (typeof MediaRecorder === 'undefined' ? undefined : FORMS[k].find(([m]) => MediaRecorder.isTypeSupported(m)))
export const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
export const nameOf = (k: Kind, d: Date, ending: string) => `${k === 'voice' ? 'Voice note' : 'Screen recording'} ${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')} ${String(d.getHours()).padStart(2, '0')}.${String(d.getMinutes()).padStart(2, '0')}.${ending}`
const able = (k: Kind) => typeof navigator !== 'undefined' && !!navigator.mediaDevices && (k === 'voice' ? 'getUserMedia' : 'getDisplayMedia') in navigator.mediaDevices && !!formOf(k)

export function Recorder({ onDone }: { onDone: (f: File) => void }) {
  const [on, setOn] = useState<Kind | null>(null), [asking, setAsking] = useState(false), [secs, setSecs] = useState(0), stop = useRef<((keep: boolean) => void) | null>(null), gone = useRef(false), done = useRef(onDone); done.current = onDone
  const voice = useSyncExternalStore(() => () => {}, () => able('voice'), () => false), screen = useSyncExternalStore(() => () => {}, () => able('screen'), () => false)
  // Leaving the editor turns the microphone off and throws the recording away.
  useEffect(() => { gone.current = false; return () => { gone.current = true; stop.current?.(false) } }, [])
  const start = async (k: Kind) => {
    const opened: MediaStream[] = [], end = () => opened.forEach((s) => s.getTracks().forEach((t) => t.stop())); let mix: AudioContext | undefined; setAsking(true)
    try {
      const [mime, ending] = formOf(k)!; let stream: MediaStream
      if (k === 'voice') opened.push(stream = await navigator.mediaDevices.getUserMedia({ audio: true }))
      else {
        const show = await navigator.mediaDevices.getDisplayMedia({ video: { frameRate: 15 }, audio: true }); opened.push(show)
        // With the speaker's voice when they allow it; the screen alone is fine too.
        const mic = await navigator.mediaDevices.getUserMedia({ audio: true }).catch(() => null); if (mic) opened.push(mic)
        const heard = opened.filter((s) => s.getAudioTracks().length); let sound: MediaStreamTrack[] = heard[0]?.getAudioTracks() ?? []
        if (heard.length > 1) { mix = new AudioContext(); const to = mix.createMediaStreamDestination(); heard.forEach((s) => mix!.createMediaStreamSource(s).connect(to)); sound = to.stream.getAudioTracks() }
        stream = new MediaStream([...show.getVideoTracks(), ...sound]); show.getVideoTracks()[0]?.addEventListener('ended', () => stop.current?.(true))
      }
      if (gone.current) { end(); void mix?.close(); return }
      const rec = new MediaRecorder(stream, { mimeType: mime, audioBitsPerSecond: 48_000, videoBitsPerSecond: 1_000_000 }), parts: Blob[] = [], began = Date.now(); let size = 0, keep = false, over = false
      const tick = setInterval(() => { const s = Math.floor((Date.now() - began) / 1000); setSecs(s); if (s >= LONGEST) stop.current?.(true) }, 500)
      const finish = () => { if (over) return; over = true; clearInterval(tick); end(); void mix?.close(); stop.current = null; if (!gone.current) setOn(null); if (keep && size && !gone.current) done.current(new File(parts, nameOf(k, new Date(began), ending), { type: mime.split(';')[0] })) }
      rec.ondataavailable = (e) => { if (e.data.size) { parts.push(e.data); size += e.data.size } if (size > LARGEST) stop.current?.(true) }
      rec.onstop = finish; rec.onerror = () => { toast.error('The recording stopped', { description: 'What was recorded until then is kept.' }); keep = true; if (rec.state === 'inactive') finish(); else rec.stop() }
      stop.current = (k2) => { keep = k2; if (rec.state === 'inactive') finish(); else rec.stop() }
      rec.start(1000); setSecs(0); setOn(k)
    } catch (e) {
      end(); void mix?.close(); const n = (e as DOMException).name
      if (k === 'screen' && n === 'NotAllowedError') return // they closed the browser's own question
      toast.error(k === 'voice' ? 'The microphone can’t be used' : 'The screen can’t be recorded', { description: n === 'NotAllowedError' ? 'Allow it for this site in your browser, then try again.' : n === 'NotFoundError' ? 'No microphone was found.' : (e as Error).message })
    } finally { if (!gone.current) setAsking(false) }
  }
  if (on) return <span className="ml-1 flex items-center gap-1 rounded-md bg-danger-soft pl-2 text-sm"><span aria-hidden className="size-2 animate-pulse rounded-full bg-danger" /><span role="status" className="sr-only">Recording</span><span role="timer" className="min-w-10 tabular-nums">{clock(secs)}</span><Button data-action="recorder.stop" size="xs" icon={Square} onClick={() => stop.current?.(true)}>Stop</Button><Tip label="Throw away"><Button data-action="recorder.discard" size="icon" variant="ghost" aria-label="Throw away" icon={X} onClick={() => stop.current?.(false)} /></Tip></span>
  return <>{voice && <Tip label="Record a voice note"><Button data-action="recorder.voice" size="icon" variant="ghost" aria-label="Record a voice note" disabled={asking} icon={Mic} onClick={() => void start('voice')} /></Tip>}{screen && <Tip label="Record your screen"><Button data-action="recorder.screen" size="icon" variant="ghost" aria-label="Record your screen" disabled={asking} icon={MonitorUp} onClick={() => void start('screen')} /></Tip>}</>
}
