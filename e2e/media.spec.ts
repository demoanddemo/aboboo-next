import {test,expect} from '@playwright/test';
function wav(seconds=4){
 const rate=16000,n=rate*seconds,b=Buffer.alloc(44+n*2);
 b.write('RIFF',0);b.writeUInt32LE(b.length-8,4);b.write('WAVEfmt ',8);b.writeUInt32LE(16,16);b.writeUInt16LE(1,20);b.writeUInt16LE(1,22);b.writeUInt32LE(rate,24);b.writeUInt32LE(rate*2,28);b.writeUInt16LE(2,32);b.writeUInt16LE(16,34);b.write('data',36);b.writeUInt32LE(n*2,40);
 for(let i=0;i<n;i++)b.writeInt16LE(Math.round(5000*Math.sin(i*2*Math.PI*440/rate)),44+i*2);
 return b;
}
async function load(page:import('@playwright/test').Page){
 await page.goto('/');
 await page.locator('input[type=file]').first().setInputFiles({name:'tone.wav',mimeType:'audio/wav',buffer:wav()});
 await expect.poll(()=>page.locator('video').evaluate(v=>v.duration)).toBe(4);
 await expect(page.getByText('拖动波形选择区间',{exact:false})).toBeVisible();
}
test('WAV playback, rate and finite repeat',async({page})=>{
 await load(page);
 await page.locator('select').first().selectOption('2');
 await expect.poll(()=>page.locator('video').evaluate(v=>v.playbackRate)).toBe(2);
 await page.locator('select').nth(1).selectOption('1');
 await page.getByRole('button',{name:'播放 / 暂停',exact:true}).click();
 await expect(page.getByText('已完成 1 次 · 已结束')).toBeVisible({timeout:10000});
 await expect.poll(()=>page.locator('video').evaluate(v=>v.paused)).toBe(true);
});
test('subtitle import, wave selection and hidden dictation',async({page})=>{
 await load(page);
 await page.locator('input[type=file]').nth(1).setInputFiles({name:'sample.srt',mimeType:'text/plain',buffer:Buffer.from('1\n00:00:00,500 --> 00:00:02,000\nHello world\n\n2\n00:00:02,100 --> 00:00:03,500\nGood morning\n')});
 await page.getByRole('button',{name:/Hello world/}).click();
 await expect.poll(()=>page.locator('video').evaluate(v=>v.currentTime)).toBeCloseTo(.5,1);
 await page.getByRole('button',{name:'进入精听训练（隐藏原文）'}).click();
 await expect(page.getByRole('button',{name:/Hello world/})).toHaveCount(0);
 await page.getByRole('textbox',{name:'整句听写'}).fill('Hello word');
 await page.getByRole('button',{name:'检查答案'}).click();
 await expect(page.getByText('正确率 50% · 1 处编辑差异')).toBeVisible();
 await page.getByRole('button',{name:'查看本地练习记录（1）'}).click();
 await expect(page.getByText(/50% · Hello world/)).toBeVisible();
});

test('waveform zoom, region drag, undo and redo',async({page})=>{
 await load(page);
 const canvas=page.locator('.wave-surface canvas');
 await page.getByRole('button',{name:'放大 ＋'}).click();
 await page.getByRole('button',{name:'全览'}).click();
 const box=await canvas.boundingBox();if(!box)throw Error('missing canvas');
 await page.mouse.move(box.x+box.width*.25,box.y+30);
 await page.mouse.down();await page.mouse.move(box.x+box.width*.75,box.y+30,{steps:12});await page.mouse.up();
 await expect(page.getByText(/A 1\.00 · B 3\.00/)).toBeVisible();
 await page.getByRole('button',{name:'撤销',exact:true}).click();
 await expect(page.getByText(/A 0\.00 · B 4\.00/)).toBeVisible();
 await page.getByRole('button',{name:'重做',exact:true}).click();
 await expect(page.getByText(/A 1\.00 · B 3\.00/)).toBeVisible();
});
test('repeat gap cancellation does not restart playback',async({page})=>{
 await load(page);
 await page.locator('select').first().selectOption('2');
 await page.locator('select').nth(1).selectOption('2');
 await page.locator('select').nth(2).selectOption('1000');
 await page.getByRole('button',{name:'播放 / 暂停',exact:true}).click();
 await expect(page.getByText('已完成 1 次 · 间隔等待')).toBeVisible({timeout:8000});
 await page.getByRole('button',{name:'播放 / 暂停',exact:true}).click();
 await expect(page.getByText('已完成 0 次 · 就绪')).toBeVisible();
 await page.waitForTimeout(1300);
 await expect.poll(()=>page.locator('video').evaluate(v=>v.paused)).toBe(true);
});

test('A-B repeat stops at interior boundary with measured overshoot',async({page})=>{
 await load(page);
 await page.locator('input[type=file]').nth(1).setInputFiles({name:'boundary.srt',mimeType:'text/plain',buffer:Buffer.from('1\n00:00:01,000 --> 00:00:02,000\nBoundary fixture\n')});
 await page.getByRole('button',{name:/Boundary fixture/}).click();
 await expect(page.getByText(/A 1\.00 · B 2\.00/)).toBeVisible();
 await page.locator('select').nth(1).selectOption('1');
 await page.locator('video').evaluate(v=>{
   const samples:number[]=[];
   const capture=()=>{if(!v.paused)samples.push(v.currentTime);requestAnimationFrame(capture)};
   requestAnimationFrame(capture);
   v.addEventListener('pause',()=>{samples.push(v.currentTime)},{once:true});
   (v as HTMLVideoElement & {repeatSamples?:number[]}).repeatSamples=samples;
 });
 await page.getByRole('button',{name:'播放 / 暂停',exact:true}).click();
 await expect(page.getByText('已完成 1 次 · 已结束')).toBeVisible({timeout:8000});
 const measured=await page.locator('video').evaluate(v=>({end:v.currentTime,max:Math.max(...((v as HTMLVideoElement & {repeatSamples?:number[]}).repeatSamples||[]))}));
 console.log('A-B sampled boundary evidence',JSON.stringify(measured));
 expect(measured.end).toBeCloseTo(2,1);
 expect(measured.max).toBeGreaterThanOrEqual(1.8);
 expect(measured.max).toBeLessThanOrEqual(2.15);
});

test('waveform interior drag without prior zoom',async({page})=>{
 await load(page);
 const canvas=page.locator('.wave-surface canvas');
 const box=await canvas.boundingBox();if(!box)throw Error('missing canvas');
 await canvas.scrollIntoViewIfNeeded();
 const stable=await canvas.boundingBox();if(!stable)throw Error('missing visible canvas');
 await page.mouse.move(stable.x+stable.width*.25,stable.y+30);
 await page.mouse.down();await page.mouse.move(stable.x+stable.width*.5,stable.y+30,{steps:10});await page.mouse.up();
 // Pointer coordinates are quantized to CSS pixels; verify the drag within 20 ms,
 // then use exact subtitle timestamps to isolate repeat-clock accuracy.
 const region=page.locator('.region-list button[aria-pressed=true]');
 await expect(region).toBeVisible();
 await expect.poll(async()=>{const s=await region.innerText();const m=s.match(/(\d+\.\d+)s\s*–\s*(\d+\.\d+)s/);return m?Math.max(Math.abs(Number(m[1])-1),Math.abs(Number(m[2])-2)):Infinity}).toBeLessThanOrEqual(.02);
 const bounds=(await region.innerText()).match(/(\d+\.\d+)s\s*–\s*(\d+\.\d+)s/);
 expect(bounds).not.toBeNull();
 expect(Math.abs(Number(bounds![1])-1)).toBeLessThanOrEqual(.02);
 expect(Math.abs(Number(bounds![2])-2)).toBeLessThanOrEqual(.02);

});

for(const format of ['mp3','mp4'] as const){
 test('generated '+format.toUpperCase()+' playback',async({page})=>{
 const {execFileSync}=await import('node:child_process');
 const {mkdtempSync,writeFileSync,readFileSync,rmSync}=await import('node:fs');
 const {tmpdir}=await import('node:os');
 const {join}=await import('node:path');
 const dir=mkdtempSync(join(tmpdir(),'aboboo-media-'));
 try{
  const source=join(dir,'tone.wav');writeFileSync(source,wav());
  const file=join(dir,'tone.'+format);
  const mime=format==='mp3'?'audio/mpeg':'video/mp4';
  const codec=format==='mp3'?'audio/mpeg':'video/mp4; codecs="avc1.42E01E, mp4a.40.2"';
  execFileSync('ffmpeg',format==='mp3'?['-nostdin','-y','-i',source,'-c:a','libmp3lame',file]:['-nostdin','-y','-f','lavfi','-i','color=c=blue:s=160x120:r=25','-i',source,'-c:v','libx264','-profile:v','baseline','-level:v','3.0','-pix_fmt','yuv420p','-c:a','aac','-shortest',file],{stdio:'pipe'});
  await page.goto('/');
  const media=page.locator('video');
  console.log(format+' codec support',await media.evaluate((v,c)=>v.canPlayType(c),codec));
  await page.locator('input[type=file]').first().setInputFiles({name:'tone.'+format,mimeType:mime,buffer:readFileSync(file)});
  try{
   await expect.poll(()=>media.evaluate(v=>Number.isFinite(v.duration)&&v.duration>3.8&&v.duration<4.3)).toBe(true);
   if(format==='mp4')await expect.poll(()=>media.evaluate(v=>v.videoWidth)).toBe(160);
   await page.locator('select').nth(1).selectOption('1');
   await page.getByRole('button',{name:'播放 / 暂停',exact:true}).click();
   await expect.poll(()=>media.evaluate(v=>v.currentTime)).toBeGreaterThan(.2);
   await expect(page.getByText('已完成 1 次 · 已结束')).toBeVisible({timeout:10000});
   await expect.poll(()=>media.evaluate(v=>v.paused)).toBe(true);
  }finally{
   console.log(format+' media evidence',JSON.stringify(await media.evaluate(v=>({duration:Number.isFinite(v.duration)?v.duration:null,readyState:v.readyState,networkState:v.networkState,error:v.error?{code:v.error.code,message:v.error.message}:null,width:v.videoWidth,currentTime:v.currentTime}))));
  }
 }finally{rmSync(dir,{recursive:true,force:true})}
 });
}

test('cloze attempt persists after reload and can be cleared',async({page})=>{
 await load(page);
 const fixture={name:'cloze.srt',mimeType:'text/plain',buffer:Buffer.from('1\n00:00:00,500 --> 00:00:02,000\nHello hello hello hello hello hello\n')};
 async function enter(){
  await page.locator('input[type=file]').nth(1).setInputFiles(fixture);
  await page.getByRole('button',{name:/Hello hello/}).click();
  await page.getByRole('button',{name:'进入精听训练（隐藏原文）'}).click();
 }
 await enter();
 await page.getByRole('combobox',{name:'听写模式'}).selectOption('cloze');
 const blanks=page.getByRole('textbox',{name:/填空 /});
 await expect(blanks.first()).toBeVisible();
 for(const blank of await blanks.all())await blank.fill('hello');
 await page.getByRole('button',{name:'检查答案'}).click();
 await expect(page.getByText('正确率 100% · 0 处编辑差异')).toBeVisible();
 await page.reload();
 await load(page);
 await enter();
 await page.getByRole('button',{name:'查看本地练习记录（1）'}).click();
 await page.getByRole('button',{name:'清空本地记录'}).click();
 await expect(page.getByRole('button',{name:'隐藏本地练习记录（0）'})).toBeVisible();
 await expect.poll(()=>page.evaluate(()=>localStorage.getItem('aboboo.dictation.attempts.v1'))).toBeNull();
});
