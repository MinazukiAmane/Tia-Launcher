import { userError } from '../userErrors'
import { t } from '../i18n'
import { useEffect, useRef, useState } from 'react'

export function UpdateWindow(): React.JSX.Element | null {
  const [versionStatus, setVersionStatus] = useState<'checking' | 'current' | 'required' | 'failed'>('checking')
  const [available, setAvailable] = useState<{ version: string } | null>(null)
  const [progress, setProgress] = useState<number | null>(null)
  const [downloading, setDownloading] = useState(false)
  const [detail, setDetail] = useState<Awaited<ReturnType<typeof window.csore.getUpdateState>>['downloadProgress']>(null)
  const [now, setNow] = useState(Date.now())
  const [downloaded, setDownloaded] = useState(false)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)


  const [installing, setInstalling] = useState(false)
  const updating = useRef(false)

  async function confirmUpdate(): Promise<void> {
    if (updating.current) return
    updating.current = true
    const retry = errorMessage !== null
    setErrorMessage(null)
    try {
      if (!downloaded) {
        setDownloading(true)
        setProgress(0)
        setDetail(null)
        await window.csore.startUpdateDownload(retry)
      }
      setInstalling(true)
      await window.csore.quitAndInstallUpdate()
    } catch (error) {
      setErrorMessage(userError(error, 'update'))
    } finally {
      updating.current = false
      setInstalling(false)
      setDownloading(false)
    }
  }

  useEffect(() => {
    if (!downloading) return
    const timer = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(timer)
  }, [downloading])

  useEffect(() => {

    function applyState(state: Awaited<ReturnType<typeof window.csore.getUpdateState>>): void {
      setVersionStatus(state.versionStatus)
      setAvailable(state.available)
      setProgress(state.progress)
      setDownloaded(state.downloaded)
      setDownloading(state.downloading)
      setDetail(state.downloadProgress)
      setErrorMessage(state.error ? userError(state.error, 'update') : null)
    }
    window.csore.getUpdateState().then(applyState).catch(() => {})

    const unsubState = window.csore.onUpdateState(applyState)
    const unsubAvailable = window.csore.onUpdateAvailable((info) => {
      setAvailable(info)
      window.csore.getUpdateState().then(applyState).catch(() => {})
    })
    const unsubProgress = window.csore.onDownloadProgress((p) => {
      setProgress(p.percent)
      setDetail(p)
      setDownloading(true)
      setNow(Date.now())
    })
    const unsubDownloaded = window.csore.onUpdateDownloaded(() => {
      setDownloaded(true)
      setErrorMessage(null)
    })
    const unsubError = window.csore.onUpdateError((message) => {
      setErrorMessage(userError(message, 'update'))
      setDownloading(false)
      setProgress(null)
      setDetail(null)
    })
    return () => {
      unsubState()
      unsubAvailable()
      unsubProgress()
      unsubDownloaded()
      unsubError()
    }
  }, [])

  if (versionStatus === 'current' && !available) return null
  if (versionStatus === 'failed' && !available) return (
    <div role="status" className="service-status">
      <span>{t("Launcher update service unavailable. You can still play installed games.")}</span>
      <button type="button" onClick={() => { void window.csore.checkForUpdate().catch(() => {}) }}>{t("Retry")}</button>
    </div>
  )

  if (!available) return (
    <div role="dialog" aria-modal="true" aria-label={t("Launcher version check")} className="fixed inset-0 z-50 flex items-center justify-center bg-zinc-950 text-white">
      <div className="w-96 rounded-lg border border-white/10 bg-zinc-900 p-6">
        <p className="text-lg font-semibold">{versionStatus === 'failed' ? t("Version check failed") : t("Checking launcher version…")}</p>
        <p className="mt-2 text-sm text-white/60">{t("If the update service is unavailable, installed games remain playable.")}</p>
        {errorMessage && <p role="alert" className="mt-2 text-xs text-red-400">{t(errorMessage)}</p>}
        {versionStatus === 'failed' && <button type="button" className="mt-4 rounded bg-yellow-400 px-3 py-2 text-black" onClick={() => { void window.csore.checkForUpdate().catch(() => {}) }}>{t("Retry check")}</button>}
        <button type="button" className="ml-3 mt-4 text-sm text-white/60" onClick={() => { void window.csore.closeWindow() }}>{t("Close launcher")}</button>
      </div>
    </div>
  )

  return (
    <div role="dialog" aria-modal="true" aria-label={t("Launcher update required")} className="fixed inset-0 z-50 flex items-center justify-center bg-zinc-950/95 text-white"><div className="w-96 rounded-lg border border-white/10 bg-zinc-900 p-6 shadow-xl">
      <p className="mb-3 text-lg font-semibold">{t("Launcher update required")}</p>
      <p className="text-sm">{t('A new launcher version ({version}) is available.', { version: available.version })}</p>
      {installing ? (
        <p role="status" className="mt-2 text-xs text-white/60">{t('Installing update and restarting…')}</p>
      ) : downloading ? (
        <div role="status" className="mt-2 text-xs text-white/60">
          <p>{progress !== null && progress >= 100 ? t("Preparing update…") : t('Downloading… {percent}%', { percent: Math.round(progress ?? 0) })}</p>
          {detail && detail.total > 0 && <p className="mt-1">
            {(detail.transferred / 1048576).toFixed(1)} / {(detail.total / 1048576).toFixed(1)} MB
            {' · '}{now - detail.updatedAt > 5000 ? '—' : (detail.bytesPerSecond / 1048576).toFixed(1)} MB/s
          </p>}
          {detail && now - detail.updatedAt >= 30000 && <p className="mt-1">{t("Waiting for the network or processing local update files…")}</p>}
        </div>
      ) : (
        <button type="button" onClick={() => { void confirmUpdate() }}
          className="mt-2 rounded bg-yellow-400 px-3 py-1 text-sm font-medium text-black hover:bg-yellow-300">
          {errorMessage ? t('Retry') : t('Update now')}
        </button>
      )}
      {errorMessage && <p role="alert" className="mt-2 text-xs text-red-400">{t(errorMessage)}</p>}
      <button type="button" className="mt-3 text-sm text-white/60" disabled={installing || downloading} onClick={() => { void window.csore.closeWindow() }}>{t("Close launcher")}</button>
      </div>
    </div>
  )
}
