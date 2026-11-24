import {expect,it} from 'vitest'
// @ts-expect-error Packaging utilities run directly in Node.
import {ownedRemovalMacro} from '../../migration/installer/owned-files.mjs'
it('never recursively deletes the installation folder or unknown game files',()=>{
 const script=ownedRemovalMacro(['Tia Launcher.exe','resources/app.bin'])
 expect(script).not.toMatch(/RMDir\s+\/r/i)
 expect(script).not.toContain('\\*')
 expect(script).not.toContain('Bin\\cstrike-online.exe')
 expect(script).toContain('Rename "$INSTDIR\\Tia Launcher.exe"')
 expect(script).toContain('Rename "$R9\\0" "$INSTDIR\\Tia Launcher.exe"')
 expect(script).not.toContain('$PLUGINSDIR\\owned-files')
})
it('rejects traversal and wildcard ownership entries',()=>{
 for(const path of ['../game','/game','game/*','C:/game','game\\file'])expect(()=>ownedRemovalMacro([path])).toThrow()
})
