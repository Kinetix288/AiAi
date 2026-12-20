
const aliases:Record<string,string>={"--ctx-size":"-c","--flash-attn":"-fa","--n-gpu-layers":"-ngl","--gpu-layers":"-ngl","--cache-type-k":"-ctk","--cache-type-v":"-ctv"}
export const toggles:Record<string,[string|null,string,string]>={
 "-fa":["on","Flash Attention","Reduce attention memory use."],
 "--load-mode":["mmap","Memory mapping","Map model files into virtual memory."],
 "--lazy-mode":["on","Lazy loading","Load pages when needed."],
 "-ngl":["99","Full GPU offload","Request up to 99 GPU layers."],
 "--spec-type":["draft-mtp","MTP","Draft two tokens on compatible models."],
 "--jinja":[null,"Jinja templates","Render the model's chat template."],
 "--no-reasoning-preserve":[null,"Drop reasoning","Omit previous reasoning from context."],
}
export const sampling=["--temp","--top-p","--top-k","--min-p","--repeat-penalty"]
const managed=new Set([...Object.keys(toggles),...sampling,"-ctk","-ctv","-c","--mmproj","--spec-draft-n-max"])
export function decode(tokens:string[]){
 const flags:Record<string,string>={},custom:string[]=[]
 for(let i=0;i<tokens.length;i++){
 const raw=tokens[i], eq=raw.indexOf("="), key=eq<0?raw:raw.slice(0,eq), k=aliases[key]??key
 if(!managed.has(k)){custom.push(raw);continue}
 if(toggles[k]?.[0]===null){flags[k]="";continue}
 if(eq>=0) flags[k]=raw.slice(eq+1)
 else if(i+1<tokens.length && !/^-[a-z-]/i.test(tokens[i+1])) flags[k]=tokens[++i]
 else custom.push(raw)
 }
 return {flags,custom}
}
export function encode(flags:Record<string,string>,custom:string[]){
 return [...Object.entries(flags).flatMap(([k,v])=>toggles[k]?.[0]===null?[k]:[k,v]),...custom]
}
export const quote=(tokens:string[])=>tokens.map(t=>/[\s"]/.test(t)||!t?JSON.stringify(t):t).join(" ")
export function parse(text:string){
 return (text.match(/"(?:\\.|[^"\\])*"|'[^']*'|\S+/g)??[]).map(t=>{
 if(t.startsWith('"')&&t.endsWith('"')){try{return JSON.parse(t) as string}catch{return t.slice(1,-1)}}
 return t.replace(/^'(.*)'$/,"$1")
 })
}
