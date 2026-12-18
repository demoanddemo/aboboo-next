import {test} from 'node:test';
import assert from 'node:assert/strict';
import {tokenize,compareDictation,cloze,recordAttempt,fillClozeWord} from '../src/dictation-model.mjs';
test("case and punctuation ignored",()=>assert.ok((()=>compareDictation("Hello, WORLD!","hello world").accuracy===100)()));
test("curly apostrophe normalized",()=>assert.ok((()=>compareDictation("Don’t stop.","don't stop").errors===0)()));
test("missing word",()=>assert.ok((()=>compareDictation("one two three","one three").operations.some(x=>x.kind==="missing"&&x.expected==="two"))()));
test("extra word",()=>assert.ok((()=>compareDictation("one two","one new two").operations.some(x=>x.kind==="extra"&&x.actual==="new"))()));
test("replacement",()=>assert.ok((()=>compareDictation("the cat","the dog").operations[1].kind==="replace")()));
test("empty answer",()=>assert.ok((()=>compareDictation("one two","").accuracy===0)()));
test("empty reference unscored",()=>assert.ok((()=>compareDictation("","extra").accuracy===null)()));
test("score never negative",()=>assert.ok((()=>compareDictation("a","x y z").accuracy===0)()));
test("Chinese individual characters",()=>assert.ok((()=>tokenize("你好世界").length===4)()));
test("cloze short sentence includes blank",()=>assert.ok((()=>cloze("hello","easy")[0].blank)()));
test("hard cloze more blanks",()=>assert.ok((()=>cloze("one two three four five six seven eight","hard").filter(x=>x.blank).length===4)()));
test("history bounded",()=>assert.ok((()=>recordAttempt(Array.from({length:200},(_,i)=>i),200).length===200)()));
test("long input rejected",()=>assert.ok((()=>{try{compareDictation("a ".repeat(501),"a");return false}catch{return true}})()));

test("mixed Han and Latin boundaries",()=>assert.deepEqual(tokenize("Hello世界123你好Don't停"),["hello","世","界","123","你","好","don't","停"]));
test("mixed spacing does not change score",()=>assert.equal(compareDictation("Hello世界","hello 世 界").accuracy,100));
test("mixed cloze uses individual Han characters",()=>assert.deepEqual(cloze("hello世界","medium"),[{word:"hello",blank:false},{word:"世",blank:false},{word:"界",blank:true}]));

test("unordered cloze fills later blank first",()=>{
 const slots=cloze("one two three four","hard");
 const result=fillClozeWord(slots,"FOUR!");
 assert.equal(result.matchedIndex,3);
 assert.equal(result.slots[3].filled,true);
 assert.equal(slots[3].filled,undefined);
 assert.equal(fillClozeWord(result.slots,"two").matchedIndex,1);
});
test("duplicate blanks are filled once each",()=>{
 const slots=cloze("a go b go","hard");
 const first=fillClozeWord(slots,"go");
 const second=fillClozeWord(first.slots,"go");
 assert.equal(first.matchedIndex,1);
 assert.equal(second.matchedIndex,3);
 assert.equal(fillClozeWord(second.slots,"go").matchedIndex,-1);
});
test("invalid or visible word leaves cloze unchanged",()=>{
 const slots=cloze("one two three four","hard");
 for(const answer of ["","one","two four","wrong"]){
  const result=fillClozeWord(slots,answer);
  assert.equal(result.matchedIndex,-1);
  assert.equal(result.slots,slots);
 }
});
