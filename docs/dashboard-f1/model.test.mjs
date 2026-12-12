import test from 'node:test';import assert from 'node:assert/strict';
import {channels,initialState,promote,reorder,overlay,configurations,keyGroups} from './model.mjs';
const originalBindings = [
 {name:'ENGINE', rows:[['A','Ignition on / off'],['S','Starter · hold'],['Q W E R','Throttle · 1 / 10 / 20 / 100%']]},
 {name:'TRANSMISSION', rows:[['↑ ↓','Shift up / down'],['Shift','Clutch fully depressed'],['T / U','Clutch in / out'],['Y','Hold clutch position']]},
 {name:'DYNO & FINE CONTROL', rows:[['D','Dyno on / off'],['H','Dyno hold'],['Space','Fine throttle + slow clutch']]},
 {name:'SIMULATION', rows:[['1 2 3','Speed · 1/10, 1/100, 1/200'],['4 5','Speed · 1/500, 1/1000'],['Release','Speed keys → real time'],['Esc','Close window']]}
];
const inventory=s=>[s.main,...s.slots].sort();
test('promotion is an exact two-way swap, not a duplicate or a move to another slot',()=>{const s=initialState(),next=promote(s,2);assert.equal(next.main,'exhaust');assert.equal(next.slots[2],'dyno');assert.deepEqual(inventory(next),inventory(s));assert.deepEqual(promote(next,2),s);assert.equal(s.main,'dyno');});
test('reordering preserves primary graph and every channel',()=>{const s=initialState(),next=reorder(s,0,5);assert.equal(next.main,'dyno');assert.equal(next.slots[5],'rpm');assert.deepEqual(inventory(next),inventory(s));assert.throws(()=>reorder(s,0,20));assert.throws(()=>promote(s,-1));});
test('overlays cannot silently mix RPM-domain and time-domain graphs',()=>{let s=initialState();assert.throws(()=>overlay(s,'rpm'));s=promote(s,0);s=overlay(s,'throttle');s=overlay(s,'intake');assert.equal(s.overlays.length,2);assert.throws(()=>overlay(s,'power'));s=overlay(s,'throttle');assert.deepEqual(s.overlays,['intake']);const dyno=promote(s,0);assert.equal(dyno.main,'dyno');assert.deepEqual(dyno.overlays,[]);});
test('readout configuration follows a channel, not its slot',()=>{const s=initialState();s.views.rpm='numeric';s.heights.rpm=200;const next=promote(reorder(s,0,3),3);assert.equal(next.main,'rpm');assert.equal(next.views.rpm,'numeric');assert.equal(next.heights.rpm,200);});
test('sample schematics have explicit cylinder counts and bank angles',()=>{assert.equal(configurations.flat4.banks*configurations.flat4.cylindersPerBank,4);assert.equal(configurations.flat4.angle,180);assert.equal(configurations.inline4.banks,1);assert.equal(configurations.v8.banks*configurations.v8.cylindersPerBank,8);});
test('every channel has a unit, domain and scale; keyboard hints retain canonical preview bindings',()=>{for(const c of Object.values(channels)){assert.ok(c.unit);assert.ok(['rpm','time'].includes(c.domain));assert.ok(c.max>0);}assert.deepEqual(keyGroups,originalBindings);});
