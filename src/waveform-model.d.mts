export interface View {start:number;span:number}
export interface Region {id:number;a:number;b:number}
export interface Snapshot {regions:Region[];activeId:number|null}
export interface History {past:Snapshot[];present:Snapshot;future:Snapshot[]}
export type HistoryAction={type:'reset'|'commit';snapshot:Snapshot}|{type:'undo'|'redo'};
export function viewport(duration:number,start:number,span:number):View;
export function zoomView(view:View,duration:number,factor:number,anchor?:number):View;
export function timeAt(view:View,fraction:number):number;
export function editRange(range:Region,mode:'a'|'b',t:number,duration:number):Region;
export function newRange(id:number,t1:number,t2:number,duration:number):Region|null;
export function historyStep(history:History|null,action:HistoryAction):History;
export function peakAt(peaks:Float32Array|null,duration:number,t1:number,t2:number):number;
