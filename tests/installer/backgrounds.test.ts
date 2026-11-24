import {expect,it} from 'vitest'
import {chooseBackground,mediaKind} from '../../src/renderer/src/installer/backgrounds'
it('selects one bundled entry using stable boundary weights',()=>{
 const items=[{src:'a.png',weight:3},{src:'b.mp4',weight:1}]
 expect(chooseBackground(items,0)?.src).toBe('a.png')
 expect(chooseBackground(items,.749)?.src).toBe('a.png')
 expect(chooseBackground(items,.75)?.src).toBe('b.mp4')
 expect(chooseBackground(items,.999)?.src).toBe('b.mp4')
})
it('ignores invalid weights and handles an empty collection',()=>{
 expect(chooseBackground([],0)).toBeNull()
 expect(chooseBackground([{src:'bad',weight:0},{src:'ok',weight:1}],.5)?.src).toBe('ok')
 expect(()=>chooseBackground([{src:'a',weight:1}],NaN)).toThrow()
})
it('handles still images, GIF animation and muted video locally',()=>{
 expect(mediaKind('background.GIF')).toBe('image')
 expect(mediaKind('background.mp4?version=1')).toBe('video')
 expect(mediaKind('background.webm')).toBe('video')
 expect(mediaKind('background.png')).toBe('image')
})
