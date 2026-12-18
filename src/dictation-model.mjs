export function tokenize(text){return (String(text).normalize("NFKC").toLocaleLowerCase("en-US").replace(/[’‘]/g,"'").match(/[\p{Script=Han}]|(?:(?!\p{Script=Han})[\p{L}\p{N}])+(?:'(?:(?!\p{Script=Han})[\p{L}\p{N}])+)*/gu)||[])}
export function compareDictation(reference,answer){
 const a=tokenize(reference),b=tokenize(answer),n=a.length,m=b.length;
 if(n>500||m>500)throw Error("单次听写最多比较 500 个词，请分句训练。");
 const dp=Array.from({length:n+1},()=>new Uint16Array(m+1));
 for(let i=0;i<=n;i++)dp[i][0]=i;for(let j=0;j<=m;j++)dp[0][j]=j;
 for(let i=1;i<=n;i++)for(let j=1;j<=m;j++)dp[i][j]=Math.min(dp[i-1][j]+1,dp[i][j-1]+1,dp[i-1][j-1]+(a[i-1]===b[j-1]?0:1));
 const operations=[];let i=n,j=m;
 while(i||j){if(i&&j&&dp[i][j]===dp[i-1][j-1]+(a[i-1]===b[j-1]?0:1)){operations.push({kind:a[i-1]===b[j-1]?"correct":"replace",expected:a[--i],actual:b[--j]})}else if(i&&dp[i][j]===dp[i-1][j]+1){operations.push({kind:"missing",expected:a[--i],actual:""})}else{operations.push({kind:"extra",expected:"",actual:b[--j]})}}
 operations.reverse();const errors=dp[n][m];return {operations,errors,referenceWords:n,accuracy:n?Math.max(0,Math.round(100*(1-errors/n))):null};
}
export function cloze(reference,level){const words=tokenize(reference);const stride=level==="easy"?4:level==="hard"?2:3;return words.map((word,i)=>({word,blank:(i+1)%stride===0||words.length<stride&&i===words.length-1}))}
export function recordAttempt(records,attempt){return [...records,attempt].slice(-200)}

// Match one submitted word to the earliest still-empty matching blank.
// Return a new array; visible words and previously filled blanks are immutable.
export function fillClozeWord(slots,answer){
 const words=tokenize(answer);
 if(words.length!==1)return {slots,matchedIndex:-1};
 const matchedIndex=slots.findIndex(slot=>slot.blank&&!slot.filled&&slot.word===words[0]);
 if(matchedIndex<0)return {slots,matchedIndex};
 return {slots:slots.map((slot,i)=>i===matchedIndex?{...slot,filled:true}:slot),matchedIndex};
}
