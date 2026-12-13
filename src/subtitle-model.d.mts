export type Format='srt'|'vtt'|'lrc'|'json';
export interface Cue {id:number;startMs:number;endMs:number;original:string;translation:string}
export function timestamp(s:string):number|null;
export function formatStamp(ms:number,comma?:boolean):string;
export function parseSubtitles(raw:string,format:Format,durationMs?:number):{cues:Cue[];warnings:string[]};
export function exportSubtitles(cues:Cue[],format:Format):string;
export function activeCue(cues:Cue[],ms:number):Cue|null;
export function updateCue(cues:Cue[],id:number,patch:Partial<Omit<Cue,'id'>>,durationMs?:number):Cue[];
export function splitCue(cues:Cue[],id:number,atMs:number,originalIndex:number,translationIndex:number,newId:number):Cue[];
export function mergeNext(cues:Cue[],id:number):Cue[];
