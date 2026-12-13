export interface RepeatState { phase:'idle'|'playing'|'waiting'|'finished'; completed:number; deadline:number; a:number; b:number; count:number; gapMs:number }
export type RepeatEvent = {type:'reset'|'stop'} | {type:'start';a:number;b:number;count:number;gapMs:number} | {type:'tick';now:number;position:number;paused?:boolean;seeking?:boolean;ended?:boolean};
export type RepeatAction = {type:'seek';time:number}|{type:'play'|'pause'};
export function repeatStep(state:RepeatState|null,event:RepeatEvent):{state:RepeatState;actions:RepeatAction[]};
