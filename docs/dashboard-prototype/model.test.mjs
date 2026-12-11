import test from 'node:test';
import assert from 'node:assert/strict';
import {engineLabel,modeLabel,points,keyGroups} from './model.mjs';
test('selected filenames are labels, not executed scripts',()=>{assert.equal(engineLabel('my_engine.mr'),'my engine');assert.equal(engineLabel('EJ25.MR'),'EJ25');assert.equal(engineLabel('.mr'),'Selected engine');});
test('dyno state labels distinguish disengaged, held and sweeping',()=>{assert.equal(modeLabel(false,true),'OFF');assert.equal(modeLabel(true,true),'HOLD');assert.equal(modeLabel(true,false),'SWEEP');});
test('chart output is deterministic and clipped to its scales',()=>{assert.equal(points([-10,4000,9000]),'0.00,140.00 400.00,70.00 800.00,0.00');});
test('banner retains supported shell bindings and speed-release semantics',()=>{const keys=keyGroups.flatMap(g=>g.rows.map(r=>r[0]));for(const key of ['A','S','Q W E R','↑ ↓','Shift','T / U','Y','D','H','Space','1 2 3','4 5','Esc'])assert.ok(keys.includes(key),key);assert.ok(keyGroups.some(g=>g.rows.some(r=>r[0]==='Release'&&r[1].includes('real time'))));});
