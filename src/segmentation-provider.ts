// Contract only: no local worker or network access implemented.
export interface SpeechSegment {startMs:number;endMs:number;text?:string;confidence?:number}
export interface SegmentationRequest {media:File;language?:string;signal?:AbortSignal;onProgress?:(fraction:number)=>void}
export interface SegmentationProvider {readonly id:string;readonly kind:'vad'|'asr';segment(request:SegmentationRequest):Promise<SpeechSegment[]>}
