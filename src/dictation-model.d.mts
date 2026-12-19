export type Operation={kind:'correct'|'replace'|'missing'|'extra';expected:string;actual:string};
export interface DictationResult{operations:Operation[];errors:number;referenceWords:number;accuracy:number|null}
export interface Attempt{at:string;reference:string;answer:string;errors:number;accuracy:number|null}
export function tokenize(text:string):string[];
export function compareDictation(reference:string,answer:string):DictationResult;
export function cloze(reference:string,level:'easy'|'medium'|'hard'):{word:string;blank:boolean}[];
export function recordAttempt(records:Attempt[],attempt:Attempt):Attempt[];

export type ClozeSlot={word:string;blank:boolean;filled?:boolean};
export function fillClozeWord(slots:ClozeSlot[],answer:string):{slots:ClozeSlot[];matchedIndex:number};
