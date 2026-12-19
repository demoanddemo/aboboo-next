import React,{useEffect,useState} from 'react';
import {compareDictation,cloze,recordAttempt,fillClozeWord,tokenize} from './dictation-model.mjs';
import type {Attempt,DictationResult} from './dictation-model.mjs';
import type {Cue} from './subtitle-model.mjs';
const key='aboboo.dictation.attempts.v1';
function readAttempts():Attempt[]{try{const v=JSON.parse(localStorage.getItem(key)||'[]');return Array.isArray(v)?v.filter(a=>a&&typeof a.reference==='string'&&typeof a.answer==='string'&&typeof a.errors==='number'&&typeof a.at==='string'&&(a.accuracy===null||typeof a.accuracy==='number')).slice(-200):[]}catch{return []}}
export function DictationPanel({cue,onPlay}:{cue:Cue;onPlay:()=>void}){
 const [mode,M]=useState<'full'|'cloze'>('full'),[level,L]=useState<'easy'|'medium'|'hard'>('medium'),[answer,A]=useState(''),[blanks,B]=useState<Record<number,string>>({}),[result,R]=useState<DictationResult|null>(null),[hint,H]=useState(false),[notice,N]=useState(''),[records,S]=useState(readAttempts),[history,SH]=useState(false),[word,W]=useState('');
 const parts=cloze(cue.original,level);
 function reset(){W('');A('');B({});R(null);H(false);N('')}
 useEffect(reset,[cue.id,cue.original,mode,level]);
 function submitWord(){const slots=parts.map((p,i)=>({...p,filled:p.blank&&tokenize(blanks[i]||'').join(' ')===p.word}));const match=fillClozeWord(slots,word);if(match.matchedIndex<0){N('未匹配到尚未完成的空格');return}B({...blanks,[match.matchedIndex]:parts[match.matchedIndex].word});W('');R(null);N('单词已归位')}
 function submit(){try{const expected=mode==='full'?cue.original:parts.filter(p=>p.blank).map(p=>p.word).join(' ');const actual=mode==='full'?answer:parts.map((p,i)=>p.blank?(blanks[i]||''):'').filter(Boolean).join(' ');const r=compareDictation(expected,actual);if(r.accuracy===null){N('无可评分文字');return}R(r);const next=recordAttempt(records,{at:new Date().toISOString(),reference:expected,answer:actual,errors:r.errors,accuracy:r.accuracy});S(next);try{localStorage.setItem(key,JSON.stringify(next));N('已记录本次练习')}catch{N('本次结果仅保留在内存中：本地存储不可用')}}catch(e){N(e instanceof Error?e.message:'评分失败')}}
 return <div className="dictation"><h3>精听训练</h3><div className="subtitle-nav"><button onClick={onPlay}>播放 / 复读本句</button><select aria-label="听写模式" value={mode} onChange={e=>M(e.target.value as 'full'|'cloze')}><option value="full">整句听写</option><option value="cloze">单词挖空</option></select>{mode==='cloze'&&<select aria-label="挖空难度" value={level} onChange={e=>L(e.target.value as 'easy'|'medium'|'hard')}><option value="easy">简单</option><option value="medium">中等</option><option value="hard">困难</option></select>}<button onClick={()=>H(!hint)}>{hint?'隐藏提示':'显示译文提示'}</button></div>
 {hint&&<p>{cue.translation||'本句暂无译文'}</p>}
 {mode==='full'?<textarea aria-label="整句听写" value={answer} onChange={e=>{A(e.target.value);R(null)}} placeholder="听到什么就写什么…"/>:<div className="cloze">{parts.map((p,i)=>p.blank?<input key={i} aria-label={'填空 '+(i+1)} value={blanks[i]||''} onChange={e=>{B({...blanks,[i]:e.target.value});R(null)}}/>:<span key={i}>{p.word}</span>)}</div>}
 {mode==='cloze'&&<div><input aria-label="非顺序抠词" value={word} onChange={e=>W(e.target.value)} onKeyDown={e=>{if(e.key==='Enter'&&!e.nativeEvent.isComposing){e.preventDefault();submitWord()}}}/><button onClick={submitWord}>校对单词</button></div>}
 <button onClick={submit} disabled={!cue.original.trim()}>检查答案</button><button onClick={reset}>重新听写</button><p role="status">{notice}</p>
 {result&&<div className="dictation-result"><strong>正确率 {result.accuracy}% · {result.errors} 处编辑差异</strong><p>忽略大小写和标点；按词编辑距离评分（非语音评分）。</p><div className="cloze">{result.operations.map((op,i)=><span key={i} data-kind={op.kind}>{op.kind==='correct'?op.expected:op.kind==='missing'?'漏：'+op.expected:op.kind==='extra'?'多：'+op.actual:op.actual+' → '+op.expected}</span>)}</div><p>参考原文：{cue.original}</p></div>}
 <button onClick={()=>SH(!history)}>{history?'隐藏':'查看'}本地练习记录（{records.length}）</button>{history&&<div><button onClick={()=>{S([]);try{localStorage.removeItem(key);N('已清空记录')}catch{N('无法清除持久记录')}}}>清空本地记录</button><div className="attempt-list">{[...records].reverse().slice(0,30).map((a,i)=><p key={i}>{a.accuracy}% · {a.reference} · {a.at.slice(0,10)}</p>)}</div></div>}
 </div>
}
