import React,{useEffect,useRef,useState} from 'react';
import {viewport,zoomView,timeAt,editRange,newRange,peakAt} from './waveform-model.mjs';
import type {Region,Snapshot,View} from './waveform-model.mjs';
type Props={duration:number;time:number;peaks:Float32Array|null;snapshot:Snapshot;canUndo:boolean;canRedo:boolean;onUndo:()=>void;onRedo:()=>void;onSeek:(t:number)=>void;onEdit:(region:Region,add:boolean)=>void;onSelect:(id:number)=>void;onDelete:()=>void};
type Drag={pointer:number;mode:'a'|'b'|'new';start:number;region:Region|null;add:boolean};
const format=(t:number)=>t.toFixed(2)+'s';
export function WaveformEditor(p:Props){
 const {duration,time,peaks,snapshot}=p;
 const canvas=useRef<HTMLCanvasElement>(null),drag=useRef<Drag|null>(null);
 const [view,setView]=useState<View>({start:0,span:0}),[preview,setPreview]=useState<Region|null>(null),[adding,setAdding]=useState(false);
 const active=snapshot.regions.find(r=>r.id===snapshot.activeId);
 const visible=viewport(duration,view.start,view.span||duration);
 const {start,span}=visible;
 const end=start+span;
 useEffect(()=>{setView(viewport(duration,0,duration));setPreview(null);setAdding(false);drag.current=null},[duration]);
 useEffect(()=>{const c=canvas.current;if(!c)return;function draw(){if(!c)return;const w=c.clientWidth,h=c.clientHeight,dpr=window.devicePixelRatio||1;c.width=Math.max(1,Math.round(w*dpr));c.height=Math.max(1,Math.round(h*dpr));const g=c.getContext('2d');if(!g||!w||!span)return;g.scale(dpr,dpr);const x=(t:number)=>(t-start)/span*w;
  g.fillStyle='#101822';g.fillRect(0,0,w,h);
  for(const r of snapshot.regions){const isActive=r.id===snapshot.activeId;if(preview&&isActive&&!adding)continue;g.fillStyle=isActive?'#23527b':'#253849';g.fillRect(x(r.a),0,x(r.b)-x(r.a),h-20)}
  if(preview){g.fillStyle='#386d9b';g.fillRect(x(preview.a),0,x(preview.b)-x(preview.a),h-20)}
  g.strokeStyle='#85bee8';g.beginPath();const columns=Math.max(1,Math.ceil(w));for(let i=0;i<columns;i++){const t1=start+i/columns*span,t2=start+(i+1)/columns*span,amp=peakAt(peaks,duration,t1,t2)*(h-28)*.48;g.moveTo(i,h/2-10-amp);g.lineTo(i,h/2-10+amp)}g.stroke();
  const r=preview||active;if(r){g.strokeStyle='#cae5ff';g.lineWidth=2;for(const t of [r.a,r.b]){g.beginPath();g.moveTo(x(t),0);g.lineTo(x(t),h-20);g.stroke()}}
  g.font='11px system-ui';g.fillStyle='#9eb1ca';for(let i=0;i<=4;i++){const t=start+i/4*span;g.fillText(format(t),Math.min(Math.max(0,x(t)),Math.max(0,w-55)),h-4)}
 }draw();const ro=new ResizeObserver(draw);ro.observe(c);return()=>ro.disconnect()},[start,span,duration,peaks,snapshot,preview,active,adding]);
 function at(e:React.PointerEvent<HTMLCanvasElement>){const r=e.currentTarget.getBoundingClientRect();return timeAt(visible,(e.clientX-r.left)/Math.max(1,r.width))}
 function down(e:React.PointerEvent<HTMLCanvasElement>){if(!span||e.button!==0||drag.current)return;const t=at(e),tol=10/Math.max(1,e.currentTarget.clientWidth)*span;const mode=!adding&&!e.shiftKey&&active&&Math.abs(t-active.a)<=tol&&Math.abs(t-active.a)<=Math.abs(t-active.b)?'a':!adding&&!e.shiftKey&&active&&Math.abs(t-active.b)<=tol?'b':'new';drag.current={pointer:e.pointerId,mode,start:t,region:active||null,add:adding||e.shiftKey||!active};e.currentTarget.setPointerCapture(e.pointerId)}
 function update(e:React.PointerEvent<HTMLCanvasElement>){const d=drag.current;if(!d||d.pointer!==e.pointerId)return null;const t=at(e);return d.mode==='new'?newRange(d.region?.id||0,d.start,t,duration):d.region?editRange(d.region,d.mode,d.region[d.mode]+t-d.start,duration):null}
 function finish(e:React.PointerEvent<HTMLCanvasElement>){const d=drag.current;if(!d||d.pointer!==e.pointerId)return;const r=update(e);drag.current=null;setPreview(null);if(r){p.onEdit(r,d.mode==='new'&&d.add);setAdding(false)}else if(d.mode==='new'){const t=at(e);const hit=[...snapshot.regions].reverse().find(q=>t>=q.a&&t<=q.b);if(hit&&hit.id!==snapshot.activeId&&!adding)p.onSelect(hit.id);else p.onSeek(t)}}
 function cancel(e:React.PointerEvent<HTMLCanvasElement>){if(drag.current?.pointer===e.pointerId){drag.current=null;setPreview(null)}}
 const cursor=span>0&&time>=start&&time<=end?(time-start)/span*100:null;
 return <div className="wave-editor"><div className="wave-tools"><button disabled={!span} onClick={()=>setView(zoomView(visible,duration,.5))}>放大 ＋</button><button disabled={!span} onClick={()=>setView(zoomView(visible,duration,2))}>缩小 −</button><button disabled={!span} onClick={()=>setView(viewport(duration,0,duration))}>全览</button><button disabled={!span} onClick={()=>setView(viewport(duration,time-span/2,span))}>定位播放头</button><button disabled={!p.canUndo} onClick={p.onUndo}>撤销</button><button disabled={!p.canRedo} onClick={p.onRedo}>重做</button><button disabled={!span} aria-pressed={adding} onClick={()=>setAdding(!adding)}>{adding?'取消新增':'新增区间'}</button></div>
 <div className="wave-surface"><canvas ref={canvas} aria-label="波形：拖动选区、拖动边界、Shift 拖动新增区间" onPointerDown={down} onPointerMove={e=>{if(drag.current?.pointer===e.pointerId)setPreview(update(e))}} onPointerUp={finish} onPointerCancel={cancel} onLostPointerCapture={cancel}/>{cursor!==null&&<div className="wave-cursor" style={{left:cursor+'%'}}/>}</div>
 <label>水平平移 <input aria-label="波形水平平移" type="range" min={0} max={Math.max(.01,duration-span)} step=".01" value={start} disabled={!span||duration-span<.01} onChange={e=>setView(viewport(duration,Number(e.target.value),span))}/></label><small>{format(start)} – {format(end)} · {adding?'拖动创建新区间':'拖动选择区间；拖动白色边界微调；Shift 拖动新增'}</small>
 <div className="region-list">{snapshot.regions.map((r,i)=><button key={r.id} aria-pressed={r.id===snapshot.activeId} onClick={()=>p.onSelect(r.id)}>区间 {i+1} · {format(r.a)} – {format(r.b)}</button>)}<button disabled={!active} onClick={p.onDelete}>删除当前区间</button></div>
 </div>
}
