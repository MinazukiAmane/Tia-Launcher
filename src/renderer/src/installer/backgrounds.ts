export type Background = {src: string; weight: number}
export function chooseBackground(items: Background[], random: number): Background | null {
 if (!Number.isFinite(random) || random < 0 || random >= 1) throw new Error('Invalid random sample')
 const valid=items.filter(item=>Number.isFinite(item.weight)&&item.weight>0)
 const total=valid.reduce((sum,item)=>sum+item.weight,0)
 if (!valid.length || !Number.isFinite(total)) return null
 let target=random*total
 for (const item of valid) {target-=item.weight;if(target<0)return item}
 return valid[valid.length-1]??null
}
export function mediaKind(source: string): 'video'|'image' {
 return /\.(mp4|webm)(?:[?#]|$)/i.test(source)?'video':'image'
}
