import React,{useEffect,useState} from 'react'
import {createRoot} from 'react-dom/client'
import {invoke} from '@tauri-apps/api/core'
import {getCurrentWindow} from '@tauri-apps/api/window'
import fallback from '../assets/hero-background.png'
import tiaLogo from '../../../../build/icon.png'
import {LAUNCHER_LANGUAGES,type LauncherLanguage} from '../launcherLanguages'
import {translate} from '../i18n'
import {chooseBackground,mediaKind} from './backgrounds'
import weights from './backgrounds/collection.json'
import {blocksBrowserShortcut} from '../windowShortcuts'
import './style.css'

type Info={version:string;operation:string;language?:LauncherLanguage;directory:string;scope:string;existing:boolean;phase:'ready'|'installing'|'complete'|'failed';requiredBytes:number;freeBytes:number|null;preview:boolean}
const native=!!(window as unknown as {__TAURI_INTERNALS__?:unknown}).__TAURI_INTERNALS__
const media=Object.entries(import.meta.glob<string>('./backgrounds/*.{png,jpg,jpeg,webp,gif,mp4,webm}',{eager:true,query:'?url',import:'default'})).map(([path,src])=>({src,weight:(weights.weights as Record<string,number>)[path.split('/').pop()!]??1}))
const temporary:Info={version:'2.2.0',operation:new URLSearchParams(location.search).has('uninstall')?'uninstall':'install',directory:String.raw`C:\Program Files\Tia Launcher`,scope:'all',existing:false,phase:'ready',requiredBytes:300*1024**2,freeBytes:20*1024**3,preview:true}
const extra:Record<string,Record<string,string>>={
 id:{'Also remove tracked game files for this user':'Hapus juga file game yang tercatat untuk pengguna ini','Launcher settings and custom files were kept.':'Pengaturan launcher dan file kustom tetap tersimpan.','Uninstall Tia Launcher?':'Hapus Tia Launcher?','Uninstall':'Hapus','Uninstalling Tia Launcher…':'Sedang menghapus Tia Launcher…','Uninstallation complete':'Penghapusan selesai','Uninstallation did not finish. Close this window and try again.':'Penghapusan belum selesai. Tutup jendela ini lalu coba lagi.','Select a language to install':'Pilih bahasa instalasi','Continue':'Lanjut','Install path':'Lokasi instalasi','Required space':'Ruang dibutuhkan','Free space':'Ruang tersedia','Install':'Instal','Installing Tia Launcher…':'Sedang menginstal Tia Launcher…','Installation complete':'Instalasi selesai','Launch':'Jalankan','Back':'Kembali','Browse':'Pilih folder','Close':'Tutup','Minimize':'Minimalkan','Create a desktop shortcut':'Buat pintasan desktop','Install for all users':'Instal untuk semua pengguna','Your existing installation folder will be kept.':'Lokasi instalasi sebelumnya tetap digunakan.','Installation did not finish. Close this window and run the installer again.':'Instalasi belum selesai. Tutup jendela ini dan jalankan installer lagi.','Cancel installation?':'Batalkan instalasi?','Your game files and launcher settings will be kept.':'File game dan pengaturan launcher tetap tersimpan.'},
 'zh-CN':{'Select a language to install':'选择安装语言','Install path':'安装位置','Required space':'所需空间','Free space':'可用空间','Installing Tia Launcher…':'正在安装 Tia Launcher…','Installation complete':'安装完成','Install':'安装','Continue':'继续','Launch':'启动','Browse':'浏览','Install for all users':'为所有用户安装'},
 ko:{'Select a language to install':'설치 언어 선택','Install path':'설치 경로','Required space':'필요한 공간','Free space':'사용 가능한 공간','Installing Tia Launcher…':'Tia Launcher 설치 중…','Installation complete':'설치 완료','Install':'설치','Continue':'계속','Launch':'실행','Browse':'찾아보기','Install for all users':'모든 사용자용으로 설치'},
 ja:{'Select a language to install':'インストール言語を選択','Install path':'インストール先','Required space':'必要な容量','Free space':'空き容量','Installing Tia Launcher…':'Tia Launcher をインストール中…','Installation complete':'インストール完了','Install':'インストール','Continue':'次へ','Launch':'起動','Browse':'参照','Install for all users':'すべてのユーザー用にインストール'},
 jv:{'Select a language to install':'Pilih basa instalasi','Install path':'Panggonan instalasi','Required space':'Papan sing dibutuhake','Free space':'Papan kosong','Installing Tia Launcher…':'Lagi nginstal Tia Launcher…','Installation complete':'Instalasi rampung','Install':'Instal','Continue':'Terusake','Launch':'Bukak','Browse':'Pilih folder','Install for all users':'Instal kanggo kabeh pangguna'}
}
function size(bytes:number){return bytes>=1024**3?`${(bytes/1024**3).toFixed(2)} GB`:`${Math.ceil(bytes/1024**2)} MB`}
function Installer(){
 const[info,setInfo]=useState<Info>(temporary),[language,setLanguage]=useState<LauncherLanguage>('en'),[page,setPage]=useState(0)
 const[directory,setDirectory]=useState(temporary.directory),[error,setError]=useState(''),[busy,setBusy]=useState(false),[cancel,setCancel]=useState(false)
 const[background]=useState(()=>chooseBackground(media,crypto.getRandomValues(new Uint32Array(1))[0]/2**32)?.src??fallback)
 const[removeGames,setRemoveGames]=useState(false)
 const[failedMedia,setFailedMedia]=useState(false),[available,setAvailable]=useState<number|null>(temporary.freeBytes)
 const t=(text:string)=>extra[language]?.[text]??translate(text,language)
 useEffect(()=>{document.documentElement.lang=language},[language])
 useEffect(()=>{
  if(!native)return
  let active=true,initialized=false
  const poll=async()=>{try{const value=await invoke<Info>('installer_info');if(!active)return;setInfo(value);if(!initialized){setDirectory(value.directory);setAvailable(value.freeBytes);if(value.language)setLanguage(value.language);initialized=true}}catch(e){if(!initialized&&active)setError(String(e))}}
  void poll();const timer=setInterval(()=>void poll(),350)
  return()=>{active=false;clearInterval(timer)}
 },[])
 useEffect(()=>{
  if(!native)return
  let active=true
  const timer=setTimeout(()=>{void invoke<number|null>('installer_space',{directory}).then(value=>{if(active)setAvailable(value)}).catch(()=>{if(active)setAvailable(null)})},200)
  return()=>{active=false;clearTimeout(timer)}
 },[directory])
 useEffect(()=>{
  const key=(event:KeyboardEvent)=>{if(blocksBrowserShortcut({key:event.key,control:event.ctrlKey,meta:event.metaKey,shift:event.shiftKey,alt:event.altKey},true)){event.preventDefault();event.stopPropagation()}}
  window.addEventListener('keydown',key,true);return()=>window.removeEventListener('keydown',key,true)
 },[])
 async function begin(){
  setError('');setBusy(true)
  try{
   if(native){await invoke('installer_begin',{request:{directory,language},removeGames});setInfo(v=>({...v,phase:'installing'}))}
   else{setInfo(v=>({...v,phase:'installing'}));setTimeout(()=>setInfo(v=>({...v,phase:'complete'})),3000)}
  }catch(e){setError(String(e))}finally{setBusy(false)}
 }
 async function close(launch=false){
  if(info.phase==='installing')return
  if(native){try{await invoke('installer_close',{launch})}catch(e){setError(String(e))}}
  else setCancel(false)
 }
 async function browse(){
  setError('');if(!native)return
  try{const folder=await invoke<string|null>('installer_folder');if(folder)setDirectory(folder)}catch(e){setError(String(e))}
 }
 const uninstall=info.operation==='uninstall'
 const installing=info.phase==='installing',complete=info.phase==='complete',failed=info.phase==='failed'
 const source=failedMedia?fallback:background
 const insufficient=available!==null&&available<info.requiredBytes
 return <main className={`setup-frame ${uninstall?'setup-uninstall':''}`}>
  <div className="setup-art" aria-hidden="true">
   {uninstall&&!media.length?<div className="setup-uninstall-art"><img src={tiaLogo} alt=""/></div>:mediaKind(source)==='video'?<video src={source} autoPlay loop muted playsInline disablePictureInPicture onError={()=>setFailedMedia(true)}/>:<img src={source} onError={()=>setFailedMedia(true)}/>}
  </div>
  <div className="setup-drag" onMouseDown={e=>{if(native&&e.button===0)void getCurrentWindow().startDragging()}}/>
  <header className="setup-header"><span className="setup-brand">TIA<span>LAUNCHER</span></span>{info.preview&&<small>Setup preview</small>}</header>
  <nav className="setup-window-buttons" aria-label="Window">
   <button aria-label={t('Minimize')} title={t('Minimize')} onClick={()=>{if(native)void invoke('installer_minimize')}}>−</button>
   <button aria-label={t('Close')} title={t('Close')} disabled={installing} onClick={()=>{if(complete||failed)void close();else setCancel(true)}}>×</button>
  </nav>
  <section className={`setup-panel ${installing?'setup-panel-progress':''}`} aria-live="polite">
   {failed?<><h1>{t(uninstall?'Uninstallation did not finish. Close this window and try again.':'Installation did not finish. Close this window and run the installer again.')}</h1><button className="setup-primary" onClick={()=>void close()}>{t('Close')}</button></>:
   complete?<><h1>{t(uninstall?'Uninstallation complete':'Installation complete')}</h1><p className="setup-note">{t(uninstall&&removeGames?'Launcher settings and custom files were kept.':'Your game files and launcher settings will be kept.')}</p><button className="setup-primary" onClick={()=>void close(!uninstall)}>{t(uninstall?'Close':'Launch')}</button></>:
   installing?<><h1>{t(uninstall?'Uninstalling Tia Launcher…':'Installing Tia Launcher…')}</h1><div className="setup-progress" role="progressbar" aria-label={t(uninstall?'Uninstalling Tia Launcher…':'Installing Tia Launcher…')}><i/></div></>:
   uninstall?<><h1>{t('Uninstall Tia Launcher?')}</h1><p className="setup-note">{t('Your game files and launcher settings will be kept.')}</p><label className="setup-remove-games"><input type="checkbox" checked={removeGames} onChange={e=>setRemoveGames(e.target.checked)}/>{t('Also remove tracked game files for this user')}</label><div className="setup-actions"><button className="setup-back" onClick={()=>void close()}>{t('Cancel')}</button><button className="setup-primary" disabled={busy} onClick={()=>void begin()}>{t('Uninstall')}</button></div></>:
   info.existing?<><h1>{t('A new launcher version ({version}) is available.').replace('{version}',info.version)}</h1><p className="setup-note">{t('Your existing installation folder will be kept.')}</p><button className="setup-primary" disabled={busy||insufficient} onClick={()=>void begin()}>{t('Update now')}</button></>:
   page===0?<><label className="setup-title" htmlFor="setup-language">{t('Select a language to install')}</label><select id="setup-language" value={language} onChange={e=>setLanguage(e.target.value as LauncherLanguage)}>{LAUNCHER_LANGUAGES.map(value=><option key={value.code} value={value.code}>{value.label}</option>)}</select><button className="setup-primary" onClick={()=>setPage(1)}>{t('Continue')}</button></>:
   <><div className="setup-path-heading"><label className="setup-title" htmlFor="setup-directory">{t('Install path')}</label><span>{t('Required space')}: {size(info.requiredBytes)}{available!==null&&<> | {t('Free space')}: {size(available!)}</>}</span></div><div className="setup-path"><input id="setup-directory" value={directory} readOnly={info.existing} maxLength={239} onChange={e=>setDirectory(e.target.value)} spellCheck={false}/><button title={t('Browse')} aria-label={t('Browse')} disabled={info.existing||busy} onClick={()=>void browse()}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6"><path d="M3 7h6l2 3h10v10H3z"/><path d="M3 7V4h7l2 3h8v3"/></svg></button></div><p className="setup-note">{t(info.existing?'Your existing installation folder will be kept.':info.scope==='all'?'Install for all users':'Only for this user')}</p><div className="setup-actions"><button className="setup-back" onClick={()=>setPage(0)}>{t('Back')}</button><button className="setup-primary" disabled={busy||insufficient||!directory.trim()} onClick={()=>void begin()}>{t('Install')}</button></div></>}
   {error&&<p className="setup-error" role="alert">{error}</p>}
  </section>
  {cancel&&<div className="setup-modal"><section role="alertdialog" aria-modal="true" aria-labelledby="setup-cancel-title"><h2 id="setup-cancel-title">{t('Cancel installation?')}</h2><div><button className="setup-back" onClick={()=>void close()}>{t('Close')}</button><button className="setup-primary" autoFocus onClick={()=>setCancel(false)}>{t('Continue')}</button></div></section></div>}
 </main>
}
createRoot(document.getElementById('root')!).render(<Installer/> )
