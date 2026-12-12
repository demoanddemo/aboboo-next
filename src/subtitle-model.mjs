export function timestamp(s){const m=String(s).trim().match(/^(?:(\d+):)?(\d{1,2}):(\d{2})(?:[.,](\d{1,3}))?$/);if(!m)return null;const h=Number(m[1]||0),min=Number(m[2]),sec=Number(m[3]);if(sec>=60||(m[1]&&min>=60))return null;const n=((h*60+min)*60+sec)*1000+Number((m[4]||"").padEnd(3,"0"));return Number.isSafeInteger(n)?n:null}
export function formatStamp(ms,comma=false){const n=Math.max(0,Math.round(ms)),h=Math.floor(n/3600000),m=Math.floor(n/60000)%60,s=Math.floor(n/1000)%60;return [h,m,s].map(x=>String(x).padStart(2,"0")).join(":")+(comma?",":".")+String(n%1000).padStart(3,"0")}
export function parseSubtitles(raw,format,durationMs=0){
 const text=raw.replace(/^\uFEFF/,"").replace(/\r\n?/g,"\n"),cues=[],warnings=[];
 const add=(startMs,endMs,original,translation="")=>{if(!Number.isSafeInteger(startMs)||!Number.isSafeInteger(endMs)||startMs<0||endMs-startMs<50){warnings.push("无效时间区间");return}cues.push({id:cues.length+1,startMs,endMs,original,translation})};
 if(format==="lrc"){
  const points=[];let offset=0;
  for(const line of text.split("\n")){const o=line.match(/^\[offset:([+-]?\d+)\]/i);if(o){offset=Number(o[1]);continue}const tags=[...line.matchAll(/\[(\d+:\d{2}(?:\.\d{1,3})?)\]/g)];if(!tags.length)continue;const value=line.slice(tags[tags.length-1].index+tags[tags.length-1][0].length).trim();for(const tag of tags){const t=timestamp(tag[1]);if(t!==null)points.push({t,value})}}
  points.sort((a,b)=>a.t-b.t);const grouped=[];
  for(const p of points){const t=Math.max(0,p.t+offset);const last=grouped[grouped.length-1];if(last&&last.t===t)last.value+="\n"+p.value;else grouped.push({t,value:p.value})}
  for(let i=0;i<grouped.length;i++){const p=grouped[i];const end=grouped[i+1]?.t??(durationMs>p.t?durationMs:p.t+3000);add(p.t,end,p.value)}if(grouped.length&&durationMs<=grouped[grouped.length-1].t)warnings.push("LRC 末句结束时间按 3 秒估算");
 }else if(format==="srt"||format==="vtt"){
  for(const block of text.trim().split(/\n[ \t]*\n+/)){const lines=block.split("\n");if(/^(WEBVTT|NOTE(?:\s|$)|STYLE(?:\s|$)|REGION(?:\s|$))/.test(lines[0].trim()))continue;const i=lines.findIndex(l=>l.includes("-->"));if(i<0){if(block.trim())warnings.push("跳过无时间戳的字幕块");continue}const m=lines[i].trim().match(/^(\S+)\s+-->\s+(\S+)(?:\s.*)?$/);if(!m){warnings.push("无效字幕时间行");continue}add(timestamp(m[1]),timestamp(m[2]),lines.slice(i+1).join("\n"))}
 }else if(format==="json"){
  const obj=JSON.parse(text);if(obj.version!==1||!Array.isArray(obj.cues))throw Error("不支持的字幕 JSON 版本");for(const c of obj.cues){if(c&&typeof c.original==="string"&&typeof c.translation==="string")add(c.startMs,c.endMs,c.original,c.translation);else warnings.push("无效 JSON 字幕")}
 }else throw Error("不支持的字幕格式");
 cues.sort((a,b)=>a.startMs-b.startMs||a.endMs-b.endMs||a.id-b.id);return {cues,warnings};
}
export function exportSubtitles(cues,format){
 const sorted=[...cues].sort((a,b)=>a.startMs-b.startMs||a.endMs-b.endMs);
 if(format==="json")return JSON.stringify({version:1,cues:sorted.map(({startMs,endMs,original,translation})=>({startMs,endMs,original,translation}))},null,2)+"\n";
 if(format==="lrc")return sorted.map(c=>{const ms=c.startMs,mm=Math.floor(ms/60000),ss=Math.floor(ms/1000)%60;return "["+String(mm).padStart(2,"0")+":"+String(ss).padStart(2,"0")+"."+String(ms%1000).padStart(3,"0")+"]"+c.original.replace(/\n/g," ") }).join("\n")+"\n";
 if(format!=="srt"&&format!=="vtt")throw Error("不支持的字幕格式");
 return (format==="vtt"?"WEBVTT\n\n":"")+sorted.map((c,i)=>(format==="srt"?String(i+1)+"\n":"")+formatStamp(c.startMs,format==="srt")+" --> "+formatStamp(c.endMs,format==="srt")+"\n"+(c.original||" ").replace(/\n[ \t]*\n+/g,"\n")).join("\n\n")+"\n";
}
export function activeCue(cues,ms){let match=null;for(const cue of cues){if(cue.startMs>ms)break;if(ms<cue.endMs)match=cue}return match}
export function updateCue(cues,id,patch,durationMs=0){const old=cues.find(c=>c.id===id);if(!old)throw Error("字幕不存在");const c={...old,...patch,id};if(!Number.isSafeInteger(c.startMs)||!Number.isSafeInteger(c.endMs)||c.startMs<0||c.endMs-c.startMs<50||(durationMs>0&&c.endMs>durationMs))throw Error("时间区间无效（至少 50 毫秒且不超过媒体时长）");return cues.map(x=>x.id===id?c:x).sort((a,b)=>a.startMs-b.startMs||a.endMs-b.endMs||a.id-b.id)}
export function splitCue(cues,id,atMs,originalIndex,translationIndex,newId){const c=cues.find(x=>x.id===id);if(!c||!Number.isSafeInteger(atMs)||atMs-c.startMs<50||c.endMs-atMs<50)throw Error("播放头必须位于句内，且两段至少 50 毫秒");const a=[...c.original],b=[...c.translation];if(!Number.isInteger(originalIndex)||originalIndex<0||originalIndex>a.length||!Number.isInteger(translationIndex)||translationIndex<0||translationIndex>b.length)throw Error("文字拆分位置无效");return cues.flatMap(x=>x.id===id?[{...c,endMs:atMs,original:a.slice(0,originalIndex).join(""),translation:b.slice(0,translationIndex).join("")},{...c,id:newId,startMs:atMs,original:a.slice(originalIndex).join(""),translation:b.slice(translationIndex).join("")}]:[x]).sort((x,y)=>x.startMs-y.startMs||x.endMs-y.endMs||x.id-y.id)}
export function mergeNext(cues,id){const i=cues.findIndex(c=>c.id===id);if(i<0||i+1>=cues.length)throw Error("没有下一句可合并");const a=cues[i],b=cues[i+1];return [...cues.slice(0,i),{...a,endMs:Math.max(a.endMs,b.endMs),original:[a.original,b.original].filter(Boolean).join("\n"),translation:[a.translation,b.translation].filter(Boolean).join("\n")},...cues.slice(i+2)].sort((x,y)=>x.startMs-y.startMs||x.endMs-y.endMs||x.id-y.id)}
