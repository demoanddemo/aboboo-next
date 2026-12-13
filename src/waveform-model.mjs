function clamp(x,lo,hi){return Math.max(lo,Math.min(hi,x))}
export function viewport(duration,start,span){if(!Number.isFinite(duration)||duration<=0)return {start:0,span:0};const s=clamp(Number.isFinite(span)?span:duration,Math.min(.25,duration),duration);return {start:clamp(Number.isFinite(start)?start:0,0,duration-s),span:s}}
export function zoomView(view,duration,factor,anchor=.5){const f=clamp(anchor,0,1);const size=viewport(duration,0,view.span*factor).span;return viewport(duration,view.start+f*(view.span-size),size)}
export function timeAt(view,fraction){return view.start+clamp(fraction,0,1)*view.span}
export function editRange(range,mode,t,duration){const min=Math.min(.05,duration);if(!Number.isFinite(t)||duration<.05)return range;if(mode==="a")return {...range,a:clamp(t,0,range.b-min)};if(mode==="b")return {...range,b:clamp(t,range.a+min,duration)};return range}
export function newRange(id,t1,t2,duration){if(![t1,t2,duration].every(Number.isFinite)||duration<.05)return null;const a=clamp(Math.min(t1,t2),0,duration),b=clamp(Math.max(t1,t2),0,duration);return b-a>=.05?{id,a,b}:null}
export function historyStep(history,action){
 if(action.type==="reset")return {past:[],present:action.snapshot,future:[]};
 if(action.type==="undo"){if(!history.past.length)return history;return {past:history.past.slice(0,-1),present:history.past[history.past.length-1],future:[history.present,...history.future]}}
 if(action.type==="redo"){if(!history.future.length)return history;return {past:[...history.past,history.present],present:history.future[0],future:history.future.slice(1)}}
 if(action.type==="commit"){if(JSON.stringify(action.snapshot)===JSON.stringify(history.present))return history;return {past:[...history.past.slice(-99),history.present],present:action.snapshot,future:[]}}
 return history;
}
export function peakAt(peaks,duration,t1,t2){if(!peaks||!peaks.length||duration<=0)return 0;const lo=clamp(Math.floor(t1/duration*peaks.length),0,peaks.length-1),hi=clamp(Math.ceil(t2/duration*peaks.length),lo+1,peaks.length);let p=0;for(let i=lo;i<hi;i++)p=Math.max(p,peaks[i]);return p}
