// Preview state only. No simulation, file parsing, or telemetry acquisition.
export const keyGroups = [
 {name:'ENGINE', rows:[['A','Ignition on / off'],['S','Starter · hold'],['Q W E R','Throttle · 1 / 10 / 20 / 100%']]},
 {name:'TRANSMISSION', rows:[['↑ ↓','Shift up / down'],['Shift','Clutch fully depressed'],['T / U','Clutch in / out'],['Y','Hold clutch position']]},
 {name:'DYNO & FINE CONTROL', rows:[['D','Dyno on / off'],['H','Dyno hold'],['Space','Fine throttle + slow clutch']]},
 {name:'SIMULATION', rows:[['1 2 3','Speed · 1/10, 1/100, 1/200'],['4 5','Speed · 1/500, 1/1000'],['Release','Speed keys → real time'],['Esc','Close window']]}
];
export function engineLabel(filename) {
 return String(filename).replace(/\.mr$/i, '').replace(/[_-]+/g, ' ').trim() || 'Selected engine';
}
export function modeLabel(enabled, held) { return !enabled ? 'OFF' : held ? 'HOLD' : 'SWEEP'; }
export function points(values, max=8000) { return values.map((v,i)=>`${(i*800/(values.length-1)).toFixed(2)},${(140-Math.max(0,Math.min(max,v))/max*140).toFixed(2)}`).join(' '); }
