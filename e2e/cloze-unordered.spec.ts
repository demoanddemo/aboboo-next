import {test, expect} from '@playwright/test';

test('unordered cloze matches duplicate words, rejects invalid input and resets', async ({page}) => {
  await page.goto('/');
  const wav = Buffer.alloc(44 + 8000 * 2 * 4);
  wav.write('RIFF', 0); wav.writeUInt32LE(wav.length - 8, 4);
  wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(8000, 24); wav.writeUInt32LE(16000, 28);
  wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34);
  wav.write('data', 36); wav.writeUInt32LE(wav.length - 44, 40);
  await page.locator('input[accept="audio/*,video/*"]').setInputFiles({name:'cloze.wav',mimeType:'audio/wav',buffer:wav});
  await expect.poll(() => page.locator('video').evaluate(v => v.duration)).toBe(4);
  await page.locator('input[accept=".srt,.vtt,.lrc,.json"]').setInputFiles({
    name:'cloze.srt',mimeType:'text/plain',
    buffer:Buffer.from('1\n00:00:00,000 --> 00:00:03,000\nwe go and go then home\n')
  });
  await page.getByRole('button',{name:'进入精听训练（隐藏原文）'}).click();
  await page.getByLabel('听写模式').selectOption('cloze');
  await page.getByLabel('挖空难度').selectOption('hard');
  const word = page.getByLabel('非顺序抠词');
  const slot = (i:number) => page.getByLabel('填空 '+i,{exact:true});
  await word.fill('HOME'); await word.press('Enter');
  await expect(slot(6)).toHaveValue('home');
  await expect(slot(2)).toHaveValue('');
  await word.fill('go'); await word.press('Enter');
  await expect(slot(2)).toHaveValue('go');
  await expect(slot(4)).toHaveValue('');
  await word.fill('wrong'); await word.press('Enter');
  await expect(page.getByText('未匹配到尚未完成的空格')).toBeVisible();
  await expect(slot(2)).toHaveValue('go');
  await expect(slot(4)).toHaveValue('');
  await word.fill('go'); await page.getByRole('button',{name:'校对单词'}).click();
  await expect(slot(4)).toHaveValue('go');
  await page.getByRole('button',{name:'检查答案'}).click();
  await expect(page.getByText('正确率 100% · 0 处编辑差异')).toBeVisible();
  await word.fill('unfinished');
  await page.getByRole('button',{name:'重新听写'}).click();
  for (const i of [2,4,6]) await expect(slot(i)).toHaveValue('');
  await expect(word).toHaveValue('');
  await expect(page.getByText('正确率 100% · 0 处编辑差异')).toHaveCount(0);
});
