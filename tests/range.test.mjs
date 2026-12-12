import {test} from 'node:test';import assert from 'node:assert/strict';import {normalizeRange,waveformPeaks} from '../src/range.mjs';
test('range bounds',()=>{assert.deepEqual(normalizeRange(9,-2,5),[0,5]);assert.deepEqual(normalizeRange(4,2,5),[2,4]);assert.deepEqual(normalizeRange(NaN,2,5),[0,0]);});
test('peaks',()=>assert.deepEqual([...waveformPeaks(new Float32Array([0,-1,.5,0]),2)],[1,.5]));
