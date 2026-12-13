import React,{useState,useRef,useEffect} from 'react';
import {createRoot} from 'react-dom/client';
import {waveformPeaks} from './range.mjs';
import './style.css';
import {SubtitlePanel} from './SubtitlePanel';
import type {Cue} from './subtitle-model.mjs';
import {WaveformEditor} from './WaveformEditor';
import {historyStep,editRange} from './waveform-model.mjs';
import type {Region,Snapshot,HistoryAction} from './waveform-model.mjs';
import {repeatStep} from './repeat-engine.mjs';
import type {RepeatState, RepeatEvent} from './repeat-engine.mjs';
function App(){
const video=useRef<HTMLVideoElement>(null),object=useRef(''),generation=useRef(0),nextId=useRef(1);
const [url,setUrl]=useState(''),[name,setName]=useState('未导入媒体'),[duration,D]=useState(0),[time,T]=useState(0),[loop,L]=useState(true),[rate,R]=useState(1),[peaks,P]=useState<Float32Array|null>(null),[notice,N]=useState('媒体仅在本机处理。'),[draft,S]=useState('');
const empty:Snapshot={regions:[],activeId:null};
const [history,setHistory]=useState(()=>historyStep(null,{type:'reset',snapshot:empty}));
const historyRef=useRef(history);
const active=history.present.regions.find(r=>r.id===history.present.activeId);
const a=active?.a??0,b=active?.b??0;
function applyHistory(action:HistoryAction){const h=historyStep(historyRef.current,action);historyRef.current=h;setHistory(h);return h.present}
function commit(snapshot:Snapshot){cancelRepeat();applyHistory({type:'commit',snapshot})}
function editRegion(region:Region,add:boolean){const current=historyRef.current.present;if(add||current.activeId===null){const r={...region,id:nextId.current++};commit({regions:[...current.regions,r],activeId:r.id})}else{const r={...region,id:current.activeId};commit({...current,regions:current.regions.map(q=>q.id===r.id?r:q)})}seek(region.a)}
function selectRegion(id:number){const current=historyRef.current.present;const r=current.regions.find(q=>q.id===id);if(!r||id===current.activeId)return;commit({...current,activeId:id});seek(r.a)}
function deleteRegion(){const current=historyRef.current.present;const regions=current.regions.filter(r=>r.id!==current.activeId);commit({regions,activeId:regions[0]?.id??null})}
function moveHistory(type:'undo'|'redo'){cancelRepeat();const s=applyHistory({type});const r=s.regions.find(q=>q.id===s.activeId);if(r)seek(r.a)}
const repeat=useRef<RepeatState>(repeatStep(null,{type:'reset'}).state);
const [repeatCount,SC]=useState('3'),[gap,SG]=useState('0'),[session,SS]=useState(repeat.current);
function send(event:RepeatEvent){
 const next=repeatStep(repeat.current,event); 
 if(next.state!==repeat.current){repeat.current=next.state;SS(next.state)}
 const el=video.current;if(!el)return;
 for(const action of next.actions){if(action.type==='pause')el.pause();else if(action.type==='seek'){el.currentTime=action.time;T(action.time)}else void el.play().catch(()=>{N('播放失败');send({type:'reset'})})}
}
function cancelRepeat(){if(repeat.current.phase==='waiting'||repeat.current.phase==='playing')send({type:'stop'});else send({type:'reset'})}
useEffect(()=>()=>{if(object.current)URL.revokeObjectURL(object.current)},[]);
async function load(f:File){const id=++generation.current;cancelRepeat();video.current?.pause();if(object.current)URL.revokeObjectURL(object.current);object.current=URL.createObjectURL(f);setUrl(object.current);setName(f.name);D(0);T(0);nextId.current=1;applyHistory({type:'reset',snapshot:{regions:[],activeId:null}});P(null);N('解码波形中');const ctx=new AudioContext();try{const buf=await ctx.decodeAudioData(await f.arrayBuffer());if(id===generation.current){P(waveformPeaks(buf.getChannelData(0),Math.max(1,Math.min(buf.length,200000,Math.ceil(buf.duration*100)))));N('拖动波形选择区间');}}catch{if(id===generation.current)N('无法解码波形，可尝试直接播放。');}finally{await ctx.close().catch(()=>{});}}
function seek(t:number){if(video.current&&duration>0){if(repeat.current.phase==='waiting'||repeat.current.phase==='playing')cancelRepeat();video.current.currentTime=Math.max(0,Math.min(duration,t));T(video.current.currentTime)}}
function selectCue(cue:Cue,play:boolean){
 const start=cue.startMs/1000,end=cue.endMs/1000;
 if(start<0||end>duration||end-start<.05)return;
 cancelRepeat();
 const current=historyRef.current.present;const r={id:current.activeId??nextId.current++,a:start,b:end};
 const regions=current.activeId===null?[...current.regions,r]:current.regions.map(q=>q.id===r.id?r:q);
 applyHistory({type:'commit',snapshot:{regions,activeId:r.id}});
 if(play){send({type:'start',a:start,b:end,count:repeatCount==='inf'?Infinity:Number(repeatCount),gapMs:Number(gap)});}else seek(start);
}
function toggle(){
 const el=video.current;if(!el||!url)return;
 if(repeat.current.phase==='waiting'||!el.paused){cancelRepeat();el.pause();return}
 if(loop&&b-a>=0.05){send({type:'start',a,b,count:repeatCount==='inf'?Infinity:Number(repeatCount),gapMs:Number(gap)});return}
 void el.play().catch(()=>N('播放失败'))
}
useEffect(()=>{if(video.current){video.current.playbackRate=rate;video.current.preservesPitch=true}},[rate,url]);
useEffect(()=>{let frame=0;function tick(){const el=video.current;if(el){send({type:'tick',now:performance.now(),position:el.currentTime,paused:el.paused,seeking:el.seeking});T(el.currentTime||0)}frame=requestAnimationFrame(tick)}frame=requestAnimationFrame(tick);return()=>cancelAnimationFrame(frame)},[url]);
useEffect(()=>{const key=(e:KeyboardEvent)=>{if(e.target instanceof HTMLElement&&e.target.closest('input,textarea,select,button,[contenteditable]'))return;if(e.code==='Space'){e.preventDefault();toggle()}else if(e.key==='ArrowLeft')seek(time-2);else if(e.key==='ArrowRight')seek(time+2)};window.addEventListener('keydown',key);return()=>window.removeEventListener('keydown',key)},[time,url,a,b,loop,duration,repeatCount,gap]);
return <main><header><small>LOCAL LANGUAGE STUDIO</small><h1>Aboboo Next · 精听工作台</h1><input type="file" accept="audio/*,video/*" onChange={e=>{const f=e.target.files?.[0];if(f)void load(f)}}/><p>{name} · {notice}</p></header><section><video ref={video} src={url||undefined} onLoadedMetadata={()=>{const d=video.current?.duration??0;if(Number.isFinite(d)){D(d);const r=d>=.05?{id:nextId.current++,a:0,b:d}:null;applyHistory({type:'reset',snapshot:{regions:r?[r]:[],activeId:r?.id??null}})}}} onEnded={()=>{const el=video.current;if(el)send({type:'tick',now:performance.now(),position:el.currentTime,paused:el.paused,seeking:el.seeking,ended:true})}} onError={()=>{cancelRepeat();N('媒体播放错误')}}/><button onClick={toggle} disabled={!url}>播放 / 暂停</button><button onClick={()=>seek(time-2)}>−2s</button><button onClick={()=>seek(time+2)}>+2s</button><select value={rate} onChange={e=>R(Number(e.target.value))}>{[.5,.75,.85,1,1.25,1.5,2].map(x=><option key={x} value={x}>{x}×</option>)}</select></section><section><h2>波形与复读</h2><WaveformEditor key={url} duration={duration} time={time} peaks={peaks} snapshot={history.present} canUndo={history.past.length>0} canRedo={history.future.length>0} onUndo={()=>moveHistory('undo')} onRedo={()=>moveHistory('redo')} onSeek={seek} onEdit={editRegion} onSelect={selectRegion} onDelete={deleteRegion}/><input aria-label="播放位置" type="range" min={0} max={duration||1} step=".01" value={time} onChange={e=>seek(Number(e.target.value))}/><button onClick={()=>{if(active){editRegion(editRange(active,'a',time,duration),false)}}}>设 A</button><button onClick={()=>{if(active){editRegion(editRange(active,'b',time,duration),false)}}}>设 B</button><label><input type="checkbox" checked={loop} onChange={e=>{cancelRepeat();L(e.target.checked)}}/>循环</label><label>次数 <select value={repeatCount} onChange={e=>{cancelRepeat();SC(e.target.value)}}>{['1','2','3','5','10','inf'].map(v=><option key={v} value={v}>{v==='inf'?'无限':v}</option>)}</select></label><label>间隔 <select value={gap} onChange={e=>{cancelRepeat();SG(e.target.value)}}>{['0','500','1000','2000','3000'].map(v=><option key={v} value={v}>{Number(v)/1000} 秒</option>)}</select></label><p>已完成 {session.completed} 次 · {({idle:'就绪',playing:'复读中',waiting:'间隔等待',finished:'已结束'})[session.phase]}</p><p>{time.toFixed(2)} / {duration.toFixed(2)} 秒 · A {a.toFixed(2)} · B {b.toFixed(2)}</p></section><SubtitlePanel key={url} duration={duration} time={time} a={a} b={b} onSelect={selectCue}/><section><h2>听写草稿</h2><textarea value={draft} onChange={e=>S(e.target.value)} placeholder="临时听写内容"/></section></main>
}
createRoot(document.getElementById('root')!).render(<App/>);
