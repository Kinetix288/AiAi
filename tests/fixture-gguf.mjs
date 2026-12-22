// Tiny untrained one-layer Llama fixture for testing server plumbing offline.
// The generated text carries no meaning. Never use these timings as a GPU benchmark.
import { writeFileSync } from "node:fs"

export function writeFixture(path) {
  const cat = (...parts) => Buffer.concat(parts)
  const u32 = n => { const b=Buffer.alloc(4); b.writeUInt32LE(n); return b }
  const u64 = n => { const b=Buffer.alloc(8); b.writeBigUInt64LE(BigInt(n)); return b }
  const f32 = n => { const b=Buffer.alloc(4); b.writeFloatLE(n); return b }
  const str = s => cat(u64(Buffer.byteLength(s)),Buffer.from(s))
  const pad = b => cat(b,Buffer.alloc((32-b.length%32)%32))
  const kv = []
  function field(key,type,value){kv.push(cat(str(key),u32(type),value))}
  function array(key,type,items){field(key,9,cat(u32(type),u64(items.length),...items))}
  field("general.architecture",8,str("llama"))
  field("general.name",8,str("AiAi offline test"))
  for (const [k,v] of Object.entries({
    "context_length":2048,"embedding_length":32,"block_count":1,"feed_forward_length":64,
    "attention.head_count":1,"attention.head_count_kv":1,"rope.dimension_count":32
  })) field("llama."+k,4,u32(v))
  field("llama.attention.layer_norm_rms_epsilon",6,f32(1e-5))
  field("tokenizer.ggml.model",8,str("llama"))
  const tokens=["<unk>","<s>","</s>",...Array.from({length:256},(_,i)=>
    "<0x"+i.toString(16).toUpperCase().padStart(2,"0")+">"),"\u2581","x","y"]
  array("tokenizer.ggml.tokens",8,tokens.map(str))
  array("tokenizer.ggml.scores",6,tokens.map(()=>f32(-1)))
  array("tokenizer.ggml.token_type",5,tokens.map((_,i)=>u32(i===0?2:i<3?3:i<259?6:1)))
  field("tokenizer.ggml.bos_token_id",4,u32(1))
  field("tokenizer.ggml.eos_token_id",4,u32(2))
  const tensors=[],data=[]
  let offset=0
  function tensor(name,...shape){
    tensors.push(cat(str(name+".weight"),u32(shape.length),...shape.map(u64),u32(0),u64(offset)))
    const b=Buffer.alloc(shape.reduce((n,x)=>n*x,4))
    if (shape.length===1) for(let i=0;i<b.length;i+=4)b.writeFloatLE(1,i)
    else if(name==="token_embd") for(let i=0;i<b.length;i+=128)b.writeFloatLE(1,i)
    else if(name==="output") b.writeFloatLE(1,260*128)
    data.push(pad(b))
    offset+=data.at(-1).length
  }
  tensor("token_embd",32,tokens.length)
  tensor("output_norm",32)
  tensor("output",32,tokens.length)
  tensor("blk.0.attn_norm",32)
  for(const name of ["q","k","v","output"])tensor("blk.0.attn_"+name,32,32)
  tensor("blk.0.ffn_norm",32)
  tensor("blk.0.ffn_gate",32,64)
  tensor("blk.0.ffn_up",32,64)
  tensor("blk.0.ffn_down",64,32)
  const header=cat(Buffer.from("GGUF"),u32(3),u64(tensors.length),u64(kv.length),...kv,...tensors)
  writeFileSync(path,cat(pad(header),...data),{flag:"wx"})
}
