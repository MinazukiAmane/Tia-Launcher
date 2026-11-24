export function ownedRemovalMacro(files){
 const unique=[...new Set(files)]
 const quote=name=>{
  if(!name||name.startsWith('/')||name.split('/').some(part=>!part||part==='.'||part==='..')||/[\\:"\r\n*?]/.test(name))throw new Error('Invalid installer-owned path')
  return name.replaceAll('$','$$').replaceAll('/','\\')
 }
 const names=unique.map(quote)
 const folders=[...new Set(unique.flatMap(name=>{const parts=name.split('/');parts.pop();return parts.map((_,i)=>quote(parts.slice(0,i+1).join('/')))}))].sort((a,b)=>b.length-a.length)
 const lines=['!macro customRemoveFiles','  SetOutPath "$TEMP"','  GetTempFileName $R9 "$INSTDIR"','  Delete "$R9"','  CreateDirectory "$R9"']
 names.forEach((name,i)=>lines.push(
  `  IfFileExists "$INSTDIR\\${name}" 0 tiaOwnedNext${i}`,
  `  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\\${name}") i.r0'`,
  '  IntOp $0 $0 & 0x410',
  '  IntCmp $0 0 +2',
  '  Goto tiaOwnedFailed',
  '  ClearErrors',
  `  Rename "$INSTDIR\\${name}" "$R9\\${i}"`,
  '  IfErrors tiaOwnedFailed',
  `  tiaOwnedNext${i}:`))
 lines.push('  Goto tiaOwnedRemoved','  tiaOwnedFailed:')
 names.forEach((name,i)=>lines.push(`  IfFileExists "$R9\\${i}" 0 +2`,`  Rename "$R9\\${i}" "$INSTDIR\\${name}"`))
 lines.push('  RMDir "$R9"','  Abort "Close apps using the launcher folder, then try again."','  tiaOwnedRemoved:')
 names.forEach((_,i)=>lines.push(`  Delete "$R9\\${i}"`))
 lines.push('  RMDir "$R9"','  Delete /REBOOTOK "$INSTDIR\\${UNINSTALL_FILENAME}"')
 folders.forEach(name=>lines.push(`  RMDir "$INSTDIR\\${name}"`))
 lines.push('  RMDir "$INSTDIR"','!macroend','')
 return lines.join('\n')
}
